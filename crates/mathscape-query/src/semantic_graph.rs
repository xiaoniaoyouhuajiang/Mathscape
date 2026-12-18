//! 语义层在来源图上的投影：共享对象、约定卡、一笔账是节点；对齐线、
//! “属于理论”、“挂账”、“约定适用于”是关系。
//!
//! 只读投影：文字全部来自已接受的地图对象，不推断、不提升可信度。

use std::collections::{BTreeMap, BTreeSet};

use mathscape_domain::{EndpointRole, EntityKind, LifecycleStatus, StableId};
use mathscape_graph::{
    IncidenceDirection, ProjectionEndpoint, ProjectionGroupId, ProjectionNode, ProjectionRelation,
    ProjectionRelationKind, ViewLayer,
};
use mathscape_store_sqlite::StoredMapObject;
use serde_json::Value;

use crate::source_graph::{SourceGraphProjectionError, object_payload, synthetic_relation_id};

pub fn semantic_kind_label(kind: &str) -> &'static str {
    match kind {
        "concept" => "概念",
        "declaration" => "精确说法",
        "theory" => "理论",
        "problem_schema" => "题型",
        "mathematical_object" => "数学对象",
        "proof" => "共享证明",
        "method_pattern" => "方法模式",
        "representation_core" => "表示核",
        "inference" => "推理",
        "transport" => "跨表示运输",
        "macro" => "可展开宏",
        _ => "共享对象",
    }
}

pub fn relation_label(relation: &str) -> &'static str {
    match relation {
        "expresses" => "说的就是",
        "specializes" => "是特例",
        "generalizes" => "是推广",
        "instance_of" => "是实例",
        "representation_of" => "换一种表示",
        "logically_equivalent" => "逻辑等价",
        "definitionally_equivalent" => "定义等价",
        "exact_realization" => "精确实现",
        "notation_for" => "是记号",
        "overlaps_with" => "部分重合",
        "incompatible_with" => "对不上",
        _ => "对齐",
    }
}

pub fn alignment_status_label(status: &str) -> &'static str {
    match status {
        "unmatched" => "未匹配",
        "retrieved_candidate" => "候选",
        "context_checked" => "已核对上下文",
        "partially_aligned" => "部分对上",
        "ambiguous" => "有歧义",
        "disputed" => "有争议",
        "incompatible" => "对不上",
        "formally_related" => "形式化相关",
        "semantically_reviewed" => "你已审阅",
        "accepted" => "你已确认",
        "rejected" => "你已否决",
        "superseded" => "已被替代",
        _ => "未知状态",
    }
}

pub fn debt_status_label(status: &str) -> &'static str {
    match status {
        "open" => "还欠着",
        "claimed_paid" => "Agent 说已还清，待你确认",
        "paid" => "你已确认还清",
        "waived" => "你已免除",
        "obsolete" => "已失效",
        _ => "未知状态",
    }
}

pub fn baseline_status_label(status: &str) -> &'static str {
    match status {
        "unchecked" => "未核对",
        "confirmed" => "已在本机 mathlib 中找到",
        "not_found" => "本机 mathlib 中没找到",
        _ => "未知",
    }
}

/// 对齐线的白话标签（契约 S9.1）。Agent 给的 `map_label` 只在模板没有
/// 更具体的说法时作备选。
pub fn alignment_plain_label(payload: &Value) -> String {
    let relation = text(payload, "relation").unwrap_or("");
    let parameter_note = |role: Option<&str>| {
        payload
            .get("parameter_map")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|entry| role.is_none_or(|role| text(entry, "role") == Some(role)))
            .find_map(|entry| {
                let map = text(entry, "map")?.trim();
                let compact: String = map.chars().filter(|c| !c.is_whitespace()).collect();
                let source = text(entry, "source").unwrap_or("");
                let target = text(entry, "target").unwrap_or("");
                let identity = source == target
                    && (compact.is_empty()
                        || ["=", "↦", "→"]
                            .iter()
                            .any(|arrow| compact == format!("{source}{arrow}{target}")));
                (!identity && !map.is_empty()).then(|| map.to_owned())
            })
    };
    let lost_first = payload
        .get("lost_information")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|item| text(item, "short"))
        .map(str::to_owned);
    let with_note = |base: &str, note: Option<String>| match note {
        Some(note) => format!("{base}：{note}"),
        None => base.to_owned(),
    };
    match relation {
        "expresses" => with_note("说的就是它", parameter_note(None)),
        "specializes" => with_note("特例", parameter_note(Some("statement_parameter"))),
        "generalizes" => with_note("推广", parameter_note(Some("statement_parameter"))),
        "overlaps_with" => with_note("部分重合", lost_first),
        _ => text(payload, "map_label")
            .map(str::to_owned)
            .unwrap_or_else(|| relation_label(relation).to_owned()),
    }
}

fn text<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(Value::as_str)
}

fn entity_label(payload: &Value, lang: mathscape_domain::DisplayLang) -> String {
    mathscape_domain::semantic_display_label(payload, lang)
        .unwrap_or_else(|| lang.fallback_entity_label().to_owned())
}

fn shorten(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        value.to_owned()
    } else {
        format!("{}…", value.chars().take(max).collect::<String>())
    }
}

fn entity_summary(payload: &Value) -> String {
    let kind = semantic_kind_label(text(payload, "semantic_kind").unwrap_or(""));
    let mut parts = vec![kind.to_owned()];
    let branches = ["/declaration/branches", "/problem_schema/branches"]
        .iter()
        .find_map(|ptr| payload.pointer(ptr).and_then(Value::as_array))
        .map_or(0, Vec::len);
    if branches > 0 {
        parts.push(format!("{branches} 个分支"));
    }
    let exclusions = [
        "/declaration/exclusions",
        "/problem_schema/exclusions",
        "/mathematical_object/exclusions",
        "/method_pattern/exclusions",
    ]
    .iter()
    .find_map(|ptr| payload.pointer(ptr).and_then(Value::as_array))
    .map_or(0, Vec::len);
    if exclusions > 0 {
        parts.push(format!("{exclusions} 处排除边界"));
    }
    if text(payload, "semantic_kind") == Some("proof") {
        let steps = payload
            .pointer("/proof/outline_steps")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        if steps > 0 {
            parts.push(format!("{steps} 步大纲"));
        }
        let transitions = payload
            .pointer("/proof/transition_refs")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        if transitions > 0 {
            parts.push(format!("{transitions} 步证明过渡"));
        }
        let completeness = match text(payload, "structural_completeness") {
            Some("transition_closed") => "步骤已闭环（未形式校验）",
            Some("transition_partial") => "含部分证明步骤",
            _ => "大纲态",
        };
        parts.push(completeness.to_owned());
    }
    if text(payload, "semantic_kind") == Some("method_pattern") {
        let instances = payload
            .pointer("/method_pattern/instance_refs")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        if instances > 0 {
            parts.push(format!("{instances} 个实例"));
        }
        let promo = match text(payload, "promotion_status") {
            Some("promoted_multi_instance") => "已升格",
            _ => "单实例候选",
        };
        parts.push(promo.to_owned());
    }
    if let Some(baseline) = payload.get("mathlib_baseline") {
        let status = baseline_status_label(text(baseline, "status").unwrap_or(""));
        match text(baseline, "decl") {
            Some(decl) => parts.push(format!("mathlib：{decl}（{status}）")),
            None => parts.push("mathlib：暂无对应名称".to_owned()),
        }
    }
    let conventions = payload
        .get("conventions")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    if conventions > 0 {
        parts.push(format!("{conventions} 条约定"));
    }
    parts.join(" · ")
}

fn representation_core_summary(payload: &Value) -> String {
    let mut parts = vec!["表示核".to_owned()];
    if let Some(carrier) = payload
        .pointer("/carrier/text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("承载：{}", shorten(carrier, 28)));
    }
    let ops = payload
        .get("operations")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    if ops > 0 {
        parts.push(format!("{ops} 个算子"));
    }
    if let Some(baseline) = payload.get("mathlib_baseline") {
        let status = baseline_status_label(text(baseline, "status").unwrap_or(""));
        if let Some(decl) = text(baseline, "decl") {
            parts.push(format!("mathlib：{decl}（{status}）"));
        }
    }
    parts.join(" · ")
}

/// 表示绑定的白话标签（契约 S14.4）。
pub fn representation_binding_plain_label(payload: &Value) -> String {
    if let Some(label) = text(payload, "map_label")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return label.to_owned();
    }
    let lost_first = payload
        .get("lost_information")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|item| text(item, "short"))
        .filter(|s| !s.trim().is_empty());
    match lost_first {
        Some(lost) => format!("绑定为（差异：{lost}）"),
        None => "绑定为".to_owned(),
    }
}

fn id_at(payload: &Value, key: &str) -> Option<StableId> {
    text(payload, key).and_then(|value| StableId::parse(value).ok())
}

fn endpoint(
    id: StableId,
    role: &str,
    direction: IncidenceDirection,
) -> Result<ProjectionEndpoint, SourceGraphProjectionError> {
    Ok(ProjectionEndpoint::new(
        id,
        EndpointRole::parse(role)?,
        None,
        direction,
    ))
}

/// 把语义对象加到 `nodes` / `relations` 里。端点不在图中的关系跳过。
pub(crate) fn project_semantic_layer(
    objects: &BTreeMap<StableId, &StoredMapObject>,
    group: &ProjectionGroupId,
    nodes: &mut Vec<ProjectionNode>,
    relations: &mut Vec<ProjectionRelation>,
    lang: mathscape_domain::DisplayLang,
) -> Result<(), SourceGraphProjectionError> {
    let of_kind = |kind: EntityKind| {
        objects
            .values()
            .copied()
            .filter(move |object| object.kind == kind)
    };
    for object in of_kind(EntityKind::SemanticEntity) {
        let payload = object_payload(object);
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::GlobalSemantic,
                entity_label(payload, lang),
            )?
            .group(group.clone())
            .summary(entity_summary(payload))?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::RepresentationCore) {
        let payload = object_payload(object);
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::GlobalSemantic,
                entity_label(payload, lang),
            )?
            .group(group.clone())
            .summary(representation_core_summary(payload))?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::DialectScope) {
        let payload = object_payload(object);
        let conventions: Vec<&str> = payload
            .get("conventions")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(|c| text(c, "text")).collect())
            .unwrap_or_default();
        let symbols = payload
            .get("local_symbols")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let mut summary = format!("约定卡 · {}", conventions.join("；"));
        if symbols > 0 {
            summary.push_str(&format!(" · {symbols} 个局部符号"));
        }
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::LocalSemantic,
                text(payload, "label").unwrap_or("约定卡"),
            )?
            .group(group.clone())
            .summary(summary)?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::Debt) {
        let payload = object_payload(object);
        let obligation = text(payload, "obligation").unwrap_or("待补的检查");
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::Rdtx,
                format!("一笔账：{}", shorten(obligation, 24)),
            )?
            .group(group.clone())
            .summary(format!(
                "{} · {}",
                debt_status_label(text(payload, "status").unwrap_or("")),
                obligation
            ))?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::ProofContext) {
        let payload = object_payload(object);
        let label = text(payload, "branch_label")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("证明上下文");
        let locals = payload
            .get("introduced_locals")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let assumptions = payload
            .get("introduced_assumptions")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let discharged = payload
            .get("discharged_assumptions")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let mut summary = format!("证明上下文 · {locals} 个局部量 · {assumptions} 条假设");
        if discharged > 0 {
            summary.push_str(&format!(" · 释放 {discharged} 条"));
        }
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::LocalSemantic,
                shorten(label, 32),
            )?
            .group(group.clone())
            .summary(summary)?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::ProofState) {
        let payload = object_payload(object);
        let goals = payload
            .get("goals")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let closed = text(payload, "state_kind") == Some("closed");
        let default_label = if closed {
            "证明状态（已闭环）".to_owned()
        } else {
            format!("证明状态（{goals} 个目标）")
        };
        let label = text(payload, "label")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_label.as_str());
        let state_text = if closed { "已闭环" } else { "待证" };
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::LocalSemantic,
                shorten(label, 32),
            )?
            .group(group.clone())
            .summary(format!(
                "证明状态 · {state_text} · {goals} 个目标 · 未形式校验"
            ))?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::ProofTransition) {
        let payload = object_payload(object);
        let label = text(payload, "operator_label")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("证明步骤");
        let kind_label = match text(payload, "transition_kind") {
            Some("rewrite") => "改写",
            Some("case_split") => "分情况",
            Some("apply") => "应用",
            Some("introduce") => "引入",
            Some("transport_step") => "运输步",
            Some("close") => "闭环",
            _ => "其他",
        };
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::LocalSemantic,
                shorten(label, 32),
            )?
            .group(group.clone())
            .summary(format!("证明步骤 · {kind_label} · 未形式校验"))?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::ExpressionCandidate) {
        let payload = object_payload(object);
        let latex = text(payload, "surface_latex")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("表达式候选");
        let status_label = match text(payload, "candidate_status") {
            Some("parsed") => "已解析（未类型检查）",
            Some("disambiguated") => "已消歧（未类型检查）",
            Some("typechecked") => "已类型检查",
            Some("rejected") => "已弃用",
            _ => "未类型检查",
        };
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::LocalSemantic,
                shorten(latex, 32),
            )?
            .group(group.clone())
            .summary(format!("表达式候选 · {status_label}"))?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::Evidence) {
        let payload = object_payload(object);
        let kind_label = match text(payload, "evidence_kind") {
            Some("source_quote") => "原文摘录",
            Some("computation") => "计算回执",
            Some("counterexample") => "反例",
            Some("llm_analysis") => "分析说明（非证明）",
            Some("typecheck") => "类型检查",
            Some("kernel_certificate") => "内核证书",
            Some("parser_output") => "解析输出",
            Some("human_review") => "人工审阅",
            _ => "证据",
        };
        let label = text(payload, "summary")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| shorten(s, 32))
            .unwrap_or_else(|| format!("证据：{kind_label}"));
        let mut parts = vec![format!("证据 · {kind_label}")];
        if let Some(scope) = text(payload, "refutation_scope") {
            let scope_zh = match scope {
                "step" => "单步",
                "branch" => "分支",
                "transport_direction" => "运输方向",
                "adapter" => "适配器",
                "statement" => "陈述",
                other => other,
            };
            parts.push(format!("反驳范围：{scope_zh}"));
        }
        let broken = payload
            .get("broken_guards")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        if broken > 0 {
            parts.push(format!("击破 {broken} 条守卫"));
        }
        if let Some(tag) = text(payload, "verification_tag") {
            let tag_zh = match tag {
                "unverified_witness" => "手工见证（未校验）",
                "receipt_backed_witness" => "含回执反例",
                "non_proof_analysis" => "非证明",
                "source_excerpt" => "原文回链",
                "sage_receipt_backed" => "Sage 回执",
                "lean_typecheck_receipt" => "Lean 类型检查回执",
                "lean_kernel_receipt" => "Lean 内核回执",
                other => other,
            };
            parts.push(tag_zh.to_owned());
        }
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::Formalization,
                label,
            )?
            .group(group.clone())
            .summary(parts.join(" · "))?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::OperationalProfile) {
        let payload = object_payload(object);
        let label = text(payload, "label")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("运行特性");
        let mut parts = vec!["运行特性".to_owned()];
        if let Some(gran) = text(payload, "granularity") {
            parts.push(format!("粒度：{gran}"));
        }
        if let Some(aud) = text(payload, "audience_kind") {
            let aud_zh = match aud {
                "learner_intro" => "入门学习者",
                "learner_proof" => "证明学习者",
                "cas_probe" => "CAS 探针",
                "lean_kernel" => "Lean 内核",
                "general" => "通用",
                other => other,
            };
            parts.push(aud_zh.to_owned());
        }
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::Rdtx,
                shorten(label, 32),
            )?
            .group(group.clone())
            .summary(parts.join(" · "))?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::TheoryAdapter) {
        let payload = object_payload(object);
        let label = text(payload, "label")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("理论适配器");
        let dir_zh = match text(payload, "directionality") {
            Some("one_way") => "单向",
            Some("partial_bidirectional") => "部分双向",
            Some("bidirectional") => "双向",
            _ => "未标方向",
        };
        let lost = payload
            .get("lost_information")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let mut parts = vec![format!("理论适配器 · {dir_zh}")];
        if lost > 0 {
            parts.push(format!("记录 {lost} 处信息损失"));
        }
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::Alignment,
                shorten(label, 32),
            )?
            .group(group.clone())
            .summary(parts.join(" · "))?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::Inference) {
        let payload = object_payload(object);
        let label = text(payload, "operator_label")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("推理");
        let level_zh = match text(payload, "level") {
            Some("kernel_level") => "内核级",
            Some("macro_level") => "宏展开级",
            _ => "策略级",
        };
        let cert_zh = match text(payload, "certification_status") {
            Some("certified") => "已附内核证书",
            _ => "候选（未形式认证）",
        };
        let n_pre = payload
            .get("premises")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::Rdtx,
                shorten(&format!("AND · {label}"), 34),
            )?
            .group(group.clone())
            .summary(format!(
                "推理（AND · {n_pre} 条前提 → 结论）· {level_zh} · {cert_zh}"
            ))?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::Transport) {
        let payload = object_payload(object);
        let label = text(payload, "label")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("跨表示运输");
        let (tier_zh, arrow) = match text(payload, "transport_tier") {
            Some("equivalence") => ("等价", "⇄"),
            Some("embedding") => ("嵌入", "→"),
            Some("theory_morphism") => ("理论态射", "→"),
            Some("heuristic_analogy") => ("启发类比", "⇢"),
            _ => ("目标归约", "→"),
        };
        let ver_zh = match text(payload, "verification_status") {
            Some("verified") => "已附内核证书",
            Some("computation_checked") => "已计算/类型核验",
            _ => "未验证候选",
        };
        let lost = payload
            .get("lost_information")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let mut parts = vec![format!("运输 {arrow} · {tier_zh} · {ver_zh}")];
        if lost > 0 {
            parts.push(format!("{lost} 处信息损失"));
        }
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::Rdtx,
                shorten(&format!("{arrow} {label}"), 34),
            )?
            .group(group.clone())
            .summary(parts.join(" · "))?
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::Macro) {
        let payload = object_payload(object);
        let label = text(payload, "label")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("宏");
        let ext_zh = match text(payload, "extension_kind") {
            Some("definitional") => "定义型",
            Some("propositional") => "命题型",
            Some("witness") => "见证型",
            Some("interface") => "接口型",
            Some("bridge") => "桥接型",
            Some("schema") => "模式型",
            _ => "扩展",
        };
        let val_zh = match text(payload, "validity") {
            Some("verified") => "已验证",
            Some("open_debt") => "含未结欠账",
            _ => "未验证",
        };
        nodes.push(
            ProjectionNode::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::Rdtx,
                shorten(label, 32),
            )?
            .group(group.clone())
            .summary(format!("宏 · {ext_zh} · {val_zh}"))?
            .lifecycle(object.lifecycle),
        );
    }
    let node_ids: BTreeSet<StableId> = nodes.iter().map(|n| n.entity_id().clone()).collect();
    let mut alignment_target: BTreeMap<StableId, (StableId, String)> = BTreeMap::new();

    for object in of_kind(EntityKind::Alignment) {
        let payload = object_payload(object);
        let source_symbol_id = payload
            .pointer("/source/symbol_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let source = id_at(payload, "source").or_else(|| {
            payload
                .pointer("/source/dialect_scope")
                .and_then(Value::as_str)
                .and_then(|value| StableId::parse(value).ok())
        });
        let (Some(source), Some(target)) = (source, id_at(payload, "target")) else {
            continue;
        };
        let relation = relation_label(text(payload, "relation").unwrap_or(""));
        let label = alignment_plain_label(payload);
        alignment_target.insert(object.stable_id.clone(), (target.clone(), label.clone()));
        if !node_ids.contains(&source) || !node_ids.contains(&target) {
            continue;
        }
        let lost = payload
            .get("lost_information")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|l| text(l, "short"))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut summary = format!(
            "对齐线 · {relation} · {}",
            alignment_status_label(text(payload, "status").unwrap_or(""))
        );
        let target_branches: Vec<&str> = payload
            .get("target_branches")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if !target_branches.is_empty() {
            summary.push_str(&format!(" · 覆盖分支：{}", target_branches.join("、")));
        }
        if let Some(sid) = source_symbol_id {
            summary.push_str(&format!(" · 局部符号：{sid}"));
        }
        let target_guards: Vec<&str> = payload
            .get("target_guards")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if !target_guards.is_empty() {
            summary.push_str(&format!(" · 针对守卫：{}", target_guards.join("、")));
        }
        if !lost.is_empty() {
            summary.push_str(&format!(" · 对不上的部分：{}", lost.join("；")));
        }
        for entry in payload
            .get("term_index_map")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|entry| entry.get("index_shift").and_then(Value::as_i64) == Some(0))
        {
            summary.push_str(&format!(
                " · 数列逐项对齐：{} = {}",
                text(entry, "source").unwrap_or("?"),
                text(entry, "target").unwrap_or("?")
            ));
        }
        relations.push(
            ProjectionRelation::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::Alignment,
                label,
                vec![
                    endpoint(source, "source", IncidenceDirection::IntoRelation)?,
                    endpoint(target, "target", IncidenceDirection::OutOfRelation)?,
                ],
            )?
            .relation_kind(ProjectionRelationKind::Aligns)
            .summary(summary)?
            .group(group.clone())
            .lifecycle(object.lifecycle),
        );
    }
    for object in of_kind(EntityKind::RepresentationBinding) {
        let payload = object_payload(object);
        let (Some(scope), Some(rep)) = (
            id_at(payload, "dialect_scope"),
            id_at(payload, "representation"),
        ) else {
            continue;
        };
        let label = representation_binding_plain_label(payload);
        alignment_target.insert(object.stable_id.clone(), (rep.clone(), label.clone()));
        if !node_ids.contains(&scope) || !node_ids.contains(&rep) {
            continue;
        }
        let symbols: Vec<&str> = payload
            .get("symbol_map")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|e| text(e, "local_symbol"))
                    .collect()
            })
            .unwrap_or_default();
        let mut summary = format!(
            "表示绑定 · {}",
            alignment_status_label(text(payload, "status").unwrap_or(""))
        );
        if !symbols.is_empty() {
            summary.push_str(&format!(" · 符号：{}", symbols.join("、")));
        }
        relations.push(
            ProjectionRelation::new(
                object.stable_id.clone(),
                object.kind,
                ViewLayer::Alignment,
                label,
                vec![
                    endpoint(scope, "dialect_scope", IncidenceDirection::IntoRelation)?,
                    endpoint(rep, "representation", IncidenceDirection::OutOfRelation)?,
                ],
            )?
            .relation_kind(ProjectionRelationKind::BindsRepresentation)
            .summary(summary)?
            .group(group.clone())
            .lifecycle(object.lifecycle),
        );
    }

    let mut synthetic = |prefix: &str,
                         kind: EntityKind,
                         relation_kind: ProjectionRelationKind,
                         label: &str,
                         summary: String,
                         from: (&StableId, &str),
                         to: (&StableId, &str),
                         lifecycle: LifecycleStatus|
     -> Result<(), SourceGraphProjectionError> {
        if !node_ids.contains(from.0) || !node_ids.contains(to.0) {
            return Ok(());
        }
        relations.push(
            ProjectionRelation::new(
                synthetic_relation_id(prefix, from.0, to.0),
                kind,
                ViewLayer::GlobalSemantic,
                label,
                vec![
                    endpoint(from.0.clone(), from.1, IncidenceDirection::IntoRelation)?,
                    endpoint(to.0.clone(), to.1, IncidenceDirection::OutOfRelation)?,
                ],
            )?
            .relation_kind(relation_kind)
            .summary(summary)?
            .group(group.clone())
            .lifecycle(lifecycle),
        );
        Ok(())
    };

    for object in of_kind(EntityKind::SemanticEntity) {
        let payload = object_payload(object);
        if let Some(theory) = id_at(payload, "home_theory") {
            synthetic(
                "in-theory",
                EntityKind::SemanticEntity,
                ProjectionRelationKind::InTheory,
                "属于理论",
                "共享对象所在的理论".to_owned(),
                (&object.stable_id, "member"),
                (&theory, "theory"),
                object.lifecycle,
            )?;
        }
        for (ptr, role, desc) in [
            ("/declaration/concept", "declaration", "精确说法所属的概念"),
            (
                "/mathematical_object/concept",
                "object",
                "数学对象所属的概念",
            ),
        ] {
            if let Some(concept) = payload
                .pointer(ptr)
                .and_then(Value::as_str)
                .and_then(|value| StableId::parse(value).ok())
                && concept != object.stable_id
            {
                synthetic(
                    "of-concept",
                    EntityKind::SemanticEntity,
                    ProjectionRelationKind::OfConcept,
                    "归属概念",
                    desc.to_owned(),
                    (&object.stable_id, role),
                    (&concept, "concept"),
                    object.lifecycle,
                )?;
            }
        }
        if let Some(decl) = payload
            .pointer("/mathematical_object/defining_declaration")
            .and_then(Value::as_str)
            .and_then(|value| StableId::parse(value).ok())
            && decl != object.stable_id
        {
            synthetic(
                "defined-by",
                EntityKind::SemanticEntity,
                ProjectionRelationKind::DefinedBy,
                "定义于",
                "定义该数学对象的精确说法".to_owned(),
                (&object.stable_id, "object"),
                (&decl, "declaration"),
                object.lifecycle,
            )?;
        }
        if let Some(target_decl) = payload
            .pointer("/proof/target_declaration")
            .and_then(Value::as_str)
            .and_then(|value| StableId::parse(value).ok())
            && target_decl != object.stable_id
        {
            synthetic(
                "proves-declaration",
                EntityKind::SemanticEntity,
                ProjectionRelationKind::ProvesDeclaration,
                "证明",
                "该共享证明所证的目标精确说法".to_owned(),
                (&object.stable_id, "proof"),
                (&target_decl, "declaration"),
                object.lifecycle,
            )?;
        }
        if let Some(root_state) = payload
            .pointer("/proof/root_state")
            .and_then(Value::as_str)
            .and_then(|value| StableId::parse(value).ok())
            && root_state != object.stable_id
        {
            synthetic(
                "has-proof-root",
                EntityKind::SemanticEntity,
                ProjectionRelationKind::HasProofRoot,
                "起始状态",
                "该共享证明的起始证明状态".to_owned(),
                (&object.stable_id, "proof"),
                (&root_state, "root_state"),
                object.lifecycle,
            )?;
        }
        let mut seen_steps = BTreeSet::new();
        for step in payload
            .pointer("/proof/transition_refs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if step == object.stable_id || !seen_steps.insert(step.clone()) {
                continue;
            }
            synthetic(
                "has-proof-step",
                EntityKind::SemanticEntity,
                ProjectionRelationKind::HasProofStep,
                "包含步骤",
                "该共享证明包含的证明过渡".to_owned(),
                (&object.stable_id, "proof"),
                (&step, "transition"),
                object.lifecycle,
            )?;
        }
        let mut seen_terminals = BTreeSet::new();
        for term in payload
            .pointer("/proof/terminal_state_refs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if term == object.stable_id || !seen_terminals.insert(term.clone()) {
                continue;
            }
            synthetic(
                "has-terminal-state",
                EntityKind::SemanticEntity,
                ProjectionRelationKind::HasTerminalState,
                "终止状态",
                "该共享证明的终止证明状态".to_owned(),
                (&object.stable_id, "proof"),
                (&term, "terminal_state"),
                object.lifecycle,
            )?;
        }
        let mut seen_methods = BTreeSet::new();
        for method in payload
            .pointer("/proof/method_patterns_used")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if method == object.stable_id || !seen_methods.insert(method.clone()) {
                continue;
            }
            synthetic(
                "uses-method",
                EntityKind::SemanticEntity,
                ProjectionRelationKind::UsesMethod,
                "使用方法",
                "该共享证明使用的方法模式".to_owned(),
                (&object.stable_id, "proof"),
                (&method, "method"),
                object.lifecycle,
            )?;
        }
        let mut seen_instances = BTreeSet::new();
        for inst in payload
            .pointer("/method_pattern/instance_refs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if inst == object.stable_id || !seen_instances.insert(inst.clone()) {
                continue;
            }
            synthetic(
                "instantiated-by",
                EntityKind::SemanticEntity,
                ProjectionRelationKind::InstantiatedBy,
                "实例",
                "该方法模式对应的具体证明或解法实例".to_owned(),
                (&object.stable_id, "method"),
                (&inst, "instance"),
                object.lifecycle,
            )?;
        }
        let mut seen_reps = BTreeSet::new();
        for rep in payload
            .pointer("/method_pattern/uses_representations")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if rep == object.stable_id || !seen_reps.insert(rep.clone()) {
                continue;
            }
            synthetic(
                "uses-representation",
                EntityKind::SemanticEntity,
                ProjectionRelationKind::UsesRepresentation,
                "使用表示",
                "该方法模式依赖的表示核".to_owned(),
                (&object.stable_id, "method"),
                (&rep, "representation"),
                object.lifecycle,
            )?;
        }
        let mut seen_macros = BTreeSet::new();
        for mac in payload
            .pointer("/method_pattern/macro_refs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if mac != object.stable_id && seen_macros.insert(mac.clone()) {
                synthetic(
                    "implemented-by-macro",
                    EntityKind::SemanticEntity,
                    ProjectionRelationKind::ImplementedByMacro,
                    "由宏实现",
                    "实现该共享方法模式的可展开宏".to_owned(),
                    (&object.stable_id, "method"),
                    (&mac, "macro"),
                    object.lifecycle,
                )?;
            }
        }
        let mut seen_proof_inf = BTreeSet::new();
        for inf in payload
            .pointer("/proof/inference_refs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if inf != object.stable_id && seen_proof_inf.insert(inf.clone()) {
                synthetic(
                    "has-inference",
                    EntityKind::SemanticEntity,
                    ProjectionRelationKind::HasInference,
                    "含推理步",
                    "该共享证明包含的 AND 推理超边".to_owned(),
                    (&object.stable_id, "proof"),
                    (&inf, "inference"),
                    object.lifecycle,
                )?;
            }
        }
        let mut seen_proof_ev = BTreeSet::new();
        for ev in payload
            .pointer("/proof/formal_evidence_refs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if ev != object.stable_id && seen_proof_ev.insert(ev.clone()) {
                synthetic(
                    "supported-by",
                    EntityKind::SemanticEntity,
                    ProjectionRelationKind::SupportedBy,
                    "引用证据",
                    "该共享证明关联的结构化证据".to_owned(),
                    (&object.stable_id, "holder"),
                    (&ev, "evidence"),
                    object.lifecycle,
                )?;
            }
        }
        let mut seen_used = BTreeSet::new();
        for ptr in [
            "/declaration/uses_entities",
            "/problem_schema/uses_entities",
            "/mathematical_object/uses_entities",
            "/proof/uses_entities",
            "/method_pattern/uses_entities",
        ] {
            for used in payload
                .pointer(ptr)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|value| StableId::parse(value).ok())
            {
                if used == object.stable_id || !seen_used.insert(used.clone()) {
                    continue;
                }
                synthetic(
                    "uses-entity",
                    EntityKind::SemanticEntity,
                    ProjectionRelationKind::UsesEntity,
                    "引用对象",
                    "该共享对象引用的其他共享对象".to_owned(),
                    (&object.stable_id, "user"),
                    (&used, "used"),
                    object.lifecycle,
                )?;
            }
        }
    }
    for object in of_kind(EntityKind::RepresentationCore) {
        let payload = object_payload(object);
        if let Some(theory) = id_at(payload, "home_theory") {
            synthetic(
                "in-theory",
                EntityKind::RepresentationCore,
                ProjectionRelationKind::InTheory,
                "属于理论",
                "表示核所在的理论".to_owned(),
                (&object.stable_id, "member"),
                (&theory, "theory"),
                object.lifecycle,
            )?;
        }
        if let Some(concept) = id_at(payload, "represented_object")
            && concept != object.stable_id
        {
            synthetic(
                "of-concept",
                EntityKind::RepresentationCore,
                ProjectionRelationKind::OfConcept,
                "编码对象",
                "该表示核所编码的数学对象".to_owned(),
                (&object.stable_id, "representation"),
                (&concept, "concept"),
                object.lifecycle,
            )?;
        }
        let mut seen_used = BTreeSet::new();
        for used in payload
            .get("uses_entities")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if Some(&used) == id_at(payload, "represented_object").as_ref()
                || used == object.stable_id
                || !seen_used.insert(used.clone())
            {
                continue;
            }
            synthetic(
                "uses-entity",
                EntityKind::RepresentationCore,
                ProjectionRelationKind::UsesEntity,
                "引用对象",
                "该表示核引用的其他共享对象".to_owned(),
                (&object.stable_id, "user"),
                (&used, "used"),
                object.lifecycle,
            )?;
        }
    }
    for object in of_kind(EntityKind::DialectScope) {
        let payload = object_payload(object);
        if let Some(anchor) = id_at(payload, "anchor_unit") {
            synthetic(
                "scope-of",
                EntityKind::DialectScope,
                ProjectionRelationKind::ScopeOf,
                "约定适用于",
                "约定卡适用于这一节及其下的内容".to_owned(),
                (&object.stable_id, "scope"),
                (&anchor, "anchor"),
                object.lifecycle,
            )?;
        }
        if let Some(parent) = id_at(payload, "parent_scope")
            && parent != object.stable_id
        {
            synthetic(
                "child-of-scope",
                EntityKind::DialectScope,
                ProjectionRelationKind::ChildOfScope,
                "继承约定卡",
                "该约定卡继承的父约定卡".to_owned(),
                (&object.stable_id, "child"),
                (&parent, "parent"),
                object.lifecycle,
            )?;
        }
    }
    for object in of_kind(EntityKind::Debt) {
        let payload = object_payload(object);
        if let Some(attached) = id_at(payload, "attached_to") {
            // 挂在对齐线上的账，画到对齐线指向的共享对象旁边。
            let (holder, summary) = match alignment_target.get(&attached) {
                Some((target, label)) => (target.clone(), format!("挂在对齐线「{label}」上")),
                None => (attached, "挂在这个对象上".to_owned()),
            };
            synthetic(
                "debt-on",
                EntityKind::Debt,
                ProjectionRelationKind::DebtOn,
                "挂账",
                summary,
                (&object.stable_id, "debt"),
                (&holder, "holder"),
                object.lifecycle,
            )?;
        }
        let mut seen_payers = BTreeSet::new();
        for entry in payload
            .get("paid_by")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(payer) = id_at(entry, "ref") else {
                continue;
            };
            if payer == object.stable_id || !seen_payers.insert(payer.clone()) {
                continue;
            };
            let summary = match text(entry, "note").filter(|s| !s.trim().is_empty()) {
                Some(note) => format!("由该对象偿还：{note}"),
                None => "偿还这笔账的对象".to_owned(),
            };
            synthetic(
                "paid-by",
                EntityKind::Debt,
                ProjectionRelationKind::PaidBy,
                "由…偿还",
                summary,
                (&object.stable_id, "debt"),
                (&payer, "payer"),
                object.lifecycle,
            )?;
        }
    }
    for object in of_kind(EntityKind::ProofContext) {
        let payload = object_payload(object);
        if let Some(parent) = id_at(payload, "parent_context")
            && parent != object.stable_id
        {
            synthetic(
                "child-of-context",
                EntityKind::ProofContext,
                ProjectionRelationKind::ChildOfContext,
                "父上下文",
                "该证明上下文继承的父上下文".to_owned(),
                (&object.stable_id, "child"),
                (&parent, "parent"),
                object.lifecycle,
            )?;
        }
        if let Some(scope) = id_at(payload, "dialect_scope") {
            synthetic(
                "in-dialect-scope",
                EntityKind::ProofContext,
                ProjectionRelationKind::InDialectScope,
                "所属约定卡",
                "该证明上下文使用的约定卡".to_owned(),
                (&object.stable_id, "context"),
                (&scope, "dialect_scope"),
                object.lifecycle,
            )?;
        }
        let mut seen_exprs = BTreeSet::new();
        for asm in payload
            .get("introduced_assumptions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(expr) = id_at(asm, "expression")
                && expr != object.stable_id
                && seen_exprs.insert(expr.clone())
            {
                synthetic(
                    "uses-expression",
                    EntityKind::ProofContext,
                    ProjectionRelationKind::UsesExpression,
                    "假设表达式",
                    "该上下文局部假设对应的表达式候选".to_owned(),
                    (&object.stable_id, "context"),
                    (&expr, "expression"),
                    object.lifecycle,
                )?;
            }
        }
    }
    for object in of_kind(EntityKind::ProofState) {
        let payload = object_payload(object);
        if let Some(ctx) = id_at(payload, "context") {
            synthetic(
                "in-context",
                EntityKind::ProofState,
                ProjectionRelationKind::InContext,
                "所在上下文",
                "该证明状态所在的证明上下文".to_owned(),
                (&object.stable_id, "state"),
                (&ctx, "context"),
                object.lifecycle,
            )?;
        }
        let mut seen_goals = BTreeSet::new();
        for goal in payload
            .get("goals")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if goal != object.stable_id && seen_goals.insert(goal.clone()) {
                synthetic(
                    "has-goal",
                    EntityKind::ProofState,
                    ProjectionRelationKind::HasGoal,
                    "待证目标",
                    "该证明状态的待证目标表达式".to_owned(),
                    (&object.stable_id, "state"),
                    (&goal, "goal"),
                    object.lifecycle,
                )?;
            }
        }
        if let Some(unit) = id_at(payload, "source_unit") {
            synthetic(
                "located-at",
                EntityKind::ProofState,
                ProjectionRelationKind::LocatedAt,
                "对应来源",
                "该证明状态对应的来源单元".to_owned(),
                (&object.stable_id, "state"),
                (&unit, "source"),
                object.lifecycle,
            )?;
        }
    }
    for object in of_kind(EntityKind::ProofTransition) {
        let payload = object_payload(object);
        let mut seen_in = BTreeSet::new();
        for state in payload
            .get("input_states")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if state != object.stable_id && seen_in.insert(state.clone()) {
                synthetic(
                    "from-state",
                    EntityKind::ProofTransition,
                    ProjectionRelationKind::FromState,
                    "输入状态",
                    "该证明过渡的输入证明状态".to_owned(),
                    (&object.stable_id, "transition"),
                    (&state, "input_state"),
                    object.lifecycle,
                )?;
            }
        }
        let mut seen_out = BTreeSet::new();
        for state in payload
            .get("output_states")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if state != object.stable_id && seen_out.insert(state.clone()) {
                synthetic(
                    "to-state",
                    EntityKind::ProofTransition,
                    ProjectionRelationKind::ToState,
                    "输出状态",
                    "该证明过渡的输出证明状态".to_owned(),
                    (&object.stable_id, "transition"),
                    (&state, "output_state"),
                    object.lifecycle,
                )?;
            }
        }
        let mut seen_used = BTreeSet::new();
        for used in payload
            .get("used_entities")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if used != object.stable_id && seen_used.insert(used.clone()) {
                synthetic(
                    "uses-entity",
                    EntityKind::ProofTransition,
                    ProjectionRelationKind::UsesEntity,
                    "引用对象",
                    "该证明过渡引用的共享对象".to_owned(),
                    (&object.stable_id, "transition"),
                    (&used, "used"),
                    object.lifecycle,
                )?;
            }
        }
        if let Some(unit) = id_at(payload, "source_unit") {
            synthetic(
                "located-at",
                EntityKind::ProofTransition,
                ProjectionRelationKind::LocatedAt,
                "对应来源",
                "该证明过渡对应的来源单元".to_owned(),
                (&object.stable_id, "transition"),
                (&unit, "source"),
                object.lifecycle,
            )?;
        }
        if let Some(tr_id) = payload
            .pointer("/transport_ref/transport")
            .and_then(Value::as_str)
            .and_then(|value| StableId::parse(value).ok())
            && tr_id != object.stable_id
        {
            let dir_zh = if payload
                .pointer("/transport_ref/direction")
                .and_then(Value::as_str)
                == Some("reverse")
            {
                "反向使用运输"
            } else {
                "使用运输"
            };
            synthetic(
                "uses-transport",
                EntityKind::ProofTransition,
                ProjectionRelationKind::UsesTransport,
                dir_zh,
                "该证明过渡应用的跨表示运输契约".to_owned(),
                (&object.stable_id, "transition"),
                (&tr_id, "transport"),
                object.lifecycle,
            )?;
        }
        let mut seen_ev = BTreeSet::new();
        for ev in payload
            .get("evidence_refs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if ev != object.stable_id && seen_ev.insert(ev.clone()) {
                synthetic(
                    "supported-by",
                    EntityKind::ProofTransition,
                    ProjectionRelationKind::SupportedBy,
                    "引用证据",
                    "该证明过渡关联的结构化证据".to_owned(),
                    (&object.stable_id, "holder"),
                    (&ev, "evidence"),
                    object.lifecycle,
                )?;
            }
        }
    }
    for object in of_kind(EntityKind::ExpressionCandidate) {
        let payload = object_payload(object);
        if let Some(scope) = id_at(payload, "dialect_scope") {
            synthetic(
                "in-dialect-scope",
                EntityKind::ExpressionCandidate,
                ProjectionRelationKind::InDialectScope,
                "所属约定卡",
                "该表达式候选所在的约定卡".to_owned(),
                (&object.stable_id, "expression"),
                (&scope, "dialect_scope"),
                object.lifecycle,
            )?;
        }
        if let Some(ctx) = id_at(payload, "proof_context") {
            synthetic(
                "in-context",
                EntityKind::ExpressionCandidate,
                ProjectionRelationKind::InContext,
                "所在上下文",
                "该表达式候选所在的证明上下文".to_owned(),
                (&object.stable_id, "expression"),
                (&ctx, "context"),
                object.lifecycle,
            )?;
        }
        let mut seen_spans = BTreeSet::new();
        for span in payload
            .get("source_spans")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if span != object.stable_id && seen_spans.insert(span.clone()) {
                synthetic(
                    "located-at",
                    EntityKind::ExpressionCandidate,
                    ProjectionRelationKind::LocatedAt,
                    "位于原文",
                    "该表达式候选对应的原文片段".to_owned(),
                    (&object.stable_id, "expression"),
                    (&span, "source_span"),
                    object.lifecycle,
                )?;
            }
        }
    }
    for object in of_kind(EntityKind::Evidence) {
        let payload = object_payload(object);
        let mut seen_supports = BTreeSet::new();
        for target in payload
            .get("supports")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if target != object.stable_id && seen_supports.insert(target.clone()) {
                synthetic(
                    "evidences",
                    EntityKind::Evidence,
                    ProjectionRelationKind::Evidences,
                    "佐证",
                    "该证据所支持或反驳的对象".to_owned(),
                    (&object.stable_id, "evidence"),
                    (&target, "target"),
                    object.lifecycle,
                )?;
            }
        }
        let mut seen_spans = BTreeSet::new();
        for span in payload
            .get("source_spans")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if span != object.stable_id && seen_spans.insert(span.clone()) {
                synthetic(
                    "backed-by-span",
                    EntityKind::Evidence,
                    ProjectionRelationKind::BackedBySpan,
                    "原文依据",
                    "该证据指向的原文片段".to_owned(),
                    (&object.stable_id, "evidence"),
                    (&span, "source_span"),
                    object.lifecycle,
                )?;
            }
        }
    }
    for object in of_kind(EntityKind::OperationalProfile) {
        if let Some(core) = id_at(object_payload(object), "representation_core")
            && core != object.stable_id
        {
            synthetic(
                "profile-of",
                EntityKind::OperationalProfile,
                ProjectionRelationKind::ProfileOf,
                "属于表示核",
                "该运行特性所描述的表示核".to_owned(),
                (&object.stable_id, "profile"),
                (&core, "representation_core"),
                object.lifecycle,
            )?;
        }
    }
    for object in of_kind(EntityKind::TheoryAdapter) {
        let payload = object_payload(object);
        if let Some(src) = id_at(payload, "source")
            && src != object.stable_id
        {
            synthetic(
                "adapts-from",
                EntityKind::TheoryAdapter,
                ProjectionRelationKind::AdaptsFrom,
                "适配自",
                "该理论适配器的源约定卡或理论".to_owned(),
                (&object.stable_id, "adapter"),
                (&src, "source"),
                object.lifecycle,
            )?;
        }
        if let Some(dst) = id_at(payload, "target_theory")
            && dst != object.stable_id
        {
            synthetic(
                "adapts-to",
                EntityKind::TheoryAdapter,
                ProjectionRelationKind::AdaptsTo,
                "适配至",
                "该理论适配器的目标理论".to_owned(),
                (&object.stable_id, "adapter"),
                (&dst, "target_theory"),
                object.lifecycle,
            )?;
        }
        let mut seen_ev = BTreeSet::new();
        for ev in payload
            .get("evidence_refs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if ev != object.stable_id && seen_ev.insert(ev.clone()) {
                synthetic(
                    "supported-by",
                    EntityKind::TheoryAdapter,
                    ProjectionRelationKind::SupportedBy,
                    "引用证据",
                    "该理论适配器关联的证据或原文".to_owned(),
                    (&object.stable_id, "holder"),
                    (&ev, "evidence"),
                    object.lifecycle,
                )?;
            }
        }
    }
    for object in of_kind(EntityKind::Inference) {
        let payload = object_payload(object);
        let mut seen_pre = BTreeSet::new();
        for pre in payload
            .get("premises")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if pre != object.stable_id && seen_pre.insert(pre.clone()) {
                synthetic(
                    "has-premise",
                    EntityKind::Inference,
                    ProjectionRelationKind::HasPremise,
                    "前提",
                    "证书方向：前提 → AND 推理（搜索方向相反）".to_owned(),
                    (&pre, "premise"),
                    (&object.stable_id, "inference"),
                    object.lifecycle,
                )?;
            }
        }
        if let Some(concl) = id_at(payload, "conclusion")
            && concl != object.stable_id
        {
            synthetic(
                "concludes",
                EntityKind::Inference,
                ProjectionRelationKind::Concludes,
                "推出",
                "证书方向：AND 推理 → 结论（搜索方向相反）".to_owned(),
                (&object.stable_id, "inference"),
                (&concl, "conclusion"),
                object.lifecycle,
            )?;
        }
        if let Some(rep) = id_at(payload, "representation")
            && rep != object.stable_id
        {
            synthetic(
                "in-representation",
                EntityKind::Inference,
                ProjectionRelationKind::InRepresentation,
                "所属表示",
                "该推理所在的表示核".to_owned(),
                (&object.stable_id, "inference"),
                (&rep, "representation"),
                object.lifecycle,
            )?;
        }
        if let Some(mac) = id_at(payload, "macro_ref")
            && mac != object.stable_id
        {
            synthetic(
                "invokes-macro",
                EntityKind::Inference,
                ProjectionRelationKind::InvokesMacro,
                "调用宏",
                "该宏级推理调用的可展开宏".to_owned(),
                (&object.stable_id, "inference"),
                (&mac, "macro"),
                object.lifecycle,
            )?;
        }
        if let Some(wt) = id_at(payload, "witness_transition")
            && wt != object.stable_id
        {
            synthetic(
                "witnessed-by",
                EntityKind::Inference,
                ProjectionRelationKind::WitnessedBy,
                "见证步骤",
                "该推理对应的中性证明过渡".to_owned(),
                (&object.stable_id, "inference"),
                (&wt, "witness"),
                object.lifecycle,
            )?;
        }
        let mut seen_exp = BTreeSet::new();
        for exp in payload
            .get("expands_to")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if exp != object.stable_id && seen_exp.insert(exp.clone()) {
                synthetic(
                    "expands-to",
                    EntityKind::Inference,
                    ProjectionRelationKind::ExpandsTo,
                    "展开为",
                    "该推理展开后的更细粒度推理".to_owned(),
                    (&object.stable_id, "outer"),
                    (&exp, "inner"),
                    object.lifecycle,
                )?;
            }
        }
        let mut seen_ev = BTreeSet::new();
        for ev in payload
            .get("evidence_refs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if ev != object.stable_id && seen_ev.insert(ev.clone()) {
                synthetic(
                    "supported-by",
                    EntityKind::Inference,
                    ProjectionRelationKind::SupportedBy,
                    "引用证据",
                    "该推理关联的证据".to_owned(),
                    (&object.stable_id, "holder"),
                    (&ev, "evidence"),
                    object.lifecycle,
                )?;
            }
        }
    }
    for object in of_kind(EntityKind::Transport) {
        let payload = object_payload(object);
        let is_equiv = text(payload, "transport_tier") == Some("equivalence");
        if let Some(src) = id_at(payload, "source_representation")
            && src != object.stable_id
        {
            synthetic(
                "transports-from",
                EntityKind::Transport,
                ProjectionRelationKind::TransportsFrom,
                if is_equiv {
                    "双向运输源"
                } else {
                    "运输自"
                },
                "该跨表示运输的源表示核".to_owned(),
                (&src, "source"),
                (&object.stable_id, "transport"),
                object.lifecycle,
            )?;
        }
        if let Some(dst) = id_at(payload, "target_representation")
            && dst != object.stable_id
        {
            synthetic(
                "transports-to",
                EntityKind::Transport,
                ProjectionRelationKind::TransportsTo,
                if is_equiv {
                    "双向运输至"
                } else {
                    "运输至"
                },
                "该跨表示运输的目标表示核".to_owned(),
                (&object.stable_id, "transport"),
                (&dst, "target"),
                object.lifecycle,
            )?;
        }
        let mut seen_w = BTreeSet::new();
        for wt in payload
            .get("witness_transitions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if wt != object.stable_id && seen_w.insert(wt.clone()) {
                synthetic(
                    "witnessed-by",
                    EntityKind::Transport,
                    ProjectionRelationKind::WitnessedBy,
                    "见证步骤",
                    "见证该运输的具体证明过渡".to_owned(),
                    (&object.stable_id, "transport"),
                    (&wt, "witness"),
                    object.lifecycle,
                )?;
            }
        }
        let mut seen_ev = BTreeSet::new();
        for key in ["rebuild_evidence_refs", "reverse_evidence_refs"] {
            for ev in payload
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|value| StableId::parse(value).ok())
            {
                if ev != object.stable_id && seen_ev.insert(ev.clone()) {
                    synthetic(
                        "supported-by",
                        EntityKind::Transport,
                        ProjectionRelationKind::SupportedBy,
                        "引用证据",
                        "该运输关联的重建或反向证据".to_owned(),
                        (&object.stable_id, "holder"),
                        (&ev, "evidence"),
                        object.lifecycle,
                    )?;
                }
            }
        }
        for ex in payload
            .get("exclusions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            for ev in ex
                .get("evidence_refs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|value| StableId::parse(value).ok())
            {
                if ev != object.stable_id && seen_ev.insert(ev.clone()) {
                    synthetic(
                        "supported-by",
                        EntityKind::Transport,
                        ProjectionRelationKind::SupportedBy,
                        "引用证据",
                        "该运输排除情形关联的反例/证据".to_owned(),
                        (&object.stable_id, "holder"),
                        (&ev, "evidence"),
                        object.lifecycle,
                    )?;
                }
            }
        }
    }
    for object in of_kind(EntityKind::Macro) {
        let payload = object_payload(object);
        if let Some(mp) = id_at(payload, "method_pattern")
            && mp != object.stable_id
        {
            synthetic(
                "implements-method",
                EntityKind::Macro,
                ProjectionRelationKind::ImplementsMethod,
                "实现方法",
                "该宏实现的共享方法模式".to_owned(),
                (&object.stable_id, "macro"),
                (&mp, "method"),
                object.lifecycle,
            )?;
        }
        if let Some(decl) = id_at(payload, "declaration")
            && decl != object.stable_id
        {
            synthetic(
                "defined-by-declaration",
                EntityKind::Macro,
                ProjectionRelationKind::DefinedByDeclaration,
                "关联声明",
                "该宏对应的共享声明".to_owned(),
                (&object.stable_id, "macro"),
                (&decl, "declaration"),
                object.lifecycle,
            )?;
        }
        let mut seen_exp = BTreeSet::new();
        for entry in payload
            .get("expansion_refs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(eid) = entry
                .get("id")
                .and_then(Value::as_str)
                .and_then(|value| StableId::parse(value).ok())
                && eid != object.stable_id
                && seen_exp.insert(eid.clone())
            {
                synthetic(
                    "expands-to",
                    EntityKind::Macro,
                    ProjectionRelationKind::ExpandsTo,
                    "展开为",
                    "该宏展开依赖的步骤、推理、运输或外部信任证据".to_owned(),
                    (&object.stable_id, "macro"),
                    (&eid, "expansion"),
                    object.lifecycle,
                )?;
            }
        }
        let mut seen_ev = BTreeSet::new();
        for ev in payload
            .get("evidence_refs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|value| StableId::parse(value).ok())
        {
            if ev != object.stable_id && seen_ev.insert(ev.clone()) {
                synthetic(
                    "supported-by",
                    EntityKind::Macro,
                    ProjectionRelationKind::SupportedBy,
                    "引用证据",
                    "该宏关联的证据".to_owned(),
                    (&object.stable_id, "holder"),
                    (&ev, "evidence"),
                    object.lifecycle,
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use mathscape_domain::{EntityKind, LifecycleStatus, RevisionId, StableId};
    use mathscape_graph::{ProjectionLens, ProjectionRelationKind};
    use mathscape_store_sqlite::{SourceMapSnapshot, StoredMapObject};
    use serde_json::{Value, json};

    use crate::source_graph::project_source_map;

    fn object(id: &str, n: usize, kind: EntityKind, payload: Value) -> StoredMapObject {
        StoredMapObject {
            stable_id: StableId::parse(id).unwrap(),
            revision_id: RevisionId::parse(format!("sha256:{:064x}", n)).unwrap(),
            kind,
            relation: false,
            payload: json!({ "payload": payload }),
            lifecycle: LifecycleStatus::Active,
        }
    }

    #[test]
    fn projects_shared_objects_alignments_debts_and_scopes() {
        let snapshot = SourceMapSnapshot {
            objects: vec![
                object(
                    "mathscape:source-unit/sec",
                    1,
                    EntityKind::SourceSemanticUnit,
                    json!({ "display_title": "第一节", "kind": "section" }),
                ),
                object(
                    "mathscape:source-unit/def",
                    2,
                    EntityKind::SourceSemanticUnit,
                    json!({ "display_title": "定义 1", "kind": "definition" }),
                ),
                object(
                    "mathscape:semantic-entity/theory",
                    3,
                    EntityKind::SemanticEntity,
                    json!({ "semantic_kind": "theory",
                            "preferred_labels": [{ "lang": "zh", "label": "斐波那契数列" }] }),
                ),
                object(
                    "mathscape:semantic-entity/fib",
                    4,
                    EntityKind::SemanticEntity,
                    json!({ "semantic_kind": "concept",
                            "home_theory": "mathscape:semantic-entity/theory",
                            "preferred_labels": [{ "lang": "en", "label": "Fibonacci" }],
                            "plain_label": "斐波那契数",
                            "mathlib_baseline": { "decl": "Nat.fib", "status": "confirmed" } }),
                ),
                object(
                    "mathscape:semantic-entity/cassini",
                    8,
                    EntityKind::SemanticEntity,
                    json!({ "semantic_kind": "declaration",
                            "home_theory": "mathscape:semantic-entity/theory",
                            "plain_label": "Cassini 恒等式",
                            "declaration": {
                                "concept": "mathscape:semantic-entity/fib",
                                "uses_entities": ["mathscape:semantic-entity/fib"]
                            } }),
                ),
                object(
                    "mathscape:alignment/a",
                    5,
                    EntityKind::Alignment,
                    json!({ "source": "mathscape:source-unit/def",
                            "target": "mathscape:semantic-entity/fib",
                            "relation": "expresses", "status": "retrieved_candidate",
                            "map_label": "说的就是",
                            "lost_information": [{ "short": "甲从 F₁ 开始" }],
                            "term_index_map": [{ "source": "f_k", "target": "F_k", "index_shift": 0 }] }),
                ),
                object(
                    "mathscape:debt/d",
                    6,
                    EntityKind::Debt,
                    json!({ "attached_to": "mathscape:alignment/a", "status": "claimed_paid",
                            "obligation": "核对首项",
                            "paid_by": [{ "ref": "mathscape:semantic-entity/cassini", "note": "归纳可证" }] }),
                ),
                object(
                    "mathscape:dialect-scope/s",
                    7,
                    EntityKind::DialectScope,
                    json!({ "label": "甲书约定", "anchor_unit": "mathscape:source-unit/sec",
                            "conventions": [{ "text": "数列从 F₁ = 1 开始" }] }),
                ),
            ],
            relation_endpoints: Default::default(),
        };
        let projection = project_source_map(&snapshot, ProjectionLens::Source).unwrap();
        assert_eq!(projection.nodes().len(), 7);
        let fib = projection
            .nodes()
            .iter()
            .find(|n| n.entity_id().as_str() == "mathscape:semantic-entity/fib")
            .unwrap();
        assert_eq!(fib.label(), "斐波那契数");
        assert_eq!(
            fib.summary_ref(),
            Some("概念 · mathlib：Nat.fib（已在本机 mathlib 中找到）")
        );
        let kinds: Vec<ProjectionRelationKind> = projection
            .relations()
            .iter()
            .map(|r| r.relation_kind_value())
            .collect();
        for expected in [
            ProjectionRelationKind::Aligns,
            ProjectionRelationKind::InTheory,
            ProjectionRelationKind::DebtOn,
            ProjectionRelationKind::ScopeOf,
            ProjectionRelationKind::UsesEntity,
            ProjectionRelationKind::OfConcept,
            ProjectionRelationKind::PaidBy,
        ] {
            assert!(kinds.contains(&expected), "{expected:?} missing: {kinds:?}");
        }
        let alignment = projection
            .relations()
            .iter()
            .find(|r| r.relation_kind_value() == ProjectionRelationKind::Aligns)
            .unwrap();
        assert_eq!(alignment.label(), "说的就是它");
        assert_eq!(
            alignment.summary_ref(),
            Some("对齐线 · 说的就是 · 候选 · 对不上的部分：甲从 F₁ 开始 · 数列逐项对齐：f_k = F_k")
        );
    }

    #[test]
    fn plain_labels_follow_the_contract_templates() {
        use super::alignment_plain_label;
        assert_eq!(
            alignment_plain_label(&json!({ "relation": "specializes",
                "parameter_map": [{ "source": "n", "target": "n", "role": "statement_parameter",
                                    "map": "乙的第 n 条 ＝ 共享的第 n+1 条" }] })),
            "特例：乙的第 n 条 ＝ 共享的第 n+1 条"
        );
        assert_eq!(
            alignment_plain_label(&json!({ "relation": "expresses",
                "parameter_map": [{ "source": "n", "target": "n", "role": "statement_parameter", "map": "n = n" }] })),
            "说的就是它"
        );
        assert_eq!(
            alignment_plain_label(&json!({ "relation": "expresses",
                "parameter_map": [{ "source": "n", "target": "n", "role": "statement_parameter", "map": "n ↦ n" }] })),
            "说的就是它"
        );
        assert_eq!(
            alignment_plain_label(&json!({ "relation": "overlaps_with",
                "lost_information": [{ "short": "缺 n = 1" }] })),
            "部分重合：缺 n = 1"
        );
        for label in [
            alignment_plain_label(&json!({ "relation": "generalizes" })),
            alignment_plain_label(&json!({ "relation": "instance_of" })),
        ] {
            for banned in ["平移", "错开", "滑动"] {
                assert!(!label.contains(banned));
            }
        }
    }
}
