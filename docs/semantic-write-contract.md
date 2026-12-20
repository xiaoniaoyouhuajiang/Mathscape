# Mathscape Phase2 契约延伸：语义层写路径（`propose_changes` 的语义对象）

> 读者：实现者与审阅者 · 起草：2026-11-13（Asia/Shanghai）· 状态：**第一条语义层 PR 的实现契约**（用户 2026-11-13 已对 §S13 的待决项拍板，见 §S13）
> 定位：`docs/phase2-write-contract.md`（下称 **P2**）的延伸章节，编号用 **S** 前缀，接在 P2 §4.2 之后；P2 未提到的规则一律沿用 P2。本文与 P2 冲突处以本文为准（仅限语义层对象）
> 依据：EMIR v0.2（`docs/rdtx/emir-source-semantics-alignment.md`，下称 **EMIR**）、R/D/T/X 规范 §4.2、`crates/mathscape-domain/src`（`entity.rs`、`trust.rs`、`map_edit.rs`、`source/*`、`semantic/*`）、`skills/mathscape-worknet/references/reader-primer.md`
> 夹具：`fixtures/emir/fibonacci-two-books/`（两本虚构教材的 Fibonacci 小节 + 6 个 change set；Rust 与前端测试都以它为输入）；教程分镜：`fixtures/emir/fibonacci-two-books/tutorial-storyboard.md`
> 标签：**[锁定]** = 用户已拍板；**[已确认]** = 此前讨论中用户同意的第一条 PR 范围；**[实现]** = 本 PR 的具体实现选择，后续 PR 可在不违背锁定项的前提下调整；**[以后]** = 明确不在第一条 PR 内

---

## S0. 一句话 / 范围

**一句话**：`propose_changes` 在来源层之外，新开四种语义层对象：**共享对象**（SemanticEntity）、**对齐线**（Alignment）、**一笔账**（Debt）和**约定卡**（最小 DialectScope）。它们和来源对象一样只进暂存；用户显式接受后才写入地图。接受不提升任何可信状态；数学判断永不阻塞提交，只生成 Debt 或审核项。

**本延伸锁定 / 确认**：
1. [锁定·2026-11-13 用户定 a] 共享对象的写法跟 **mathlib** 保持一致，对象上注明所用约定（如 F₀ = 0），并引用 mathlib 中的对应声明作为参照基线。
2. [锁定·2026-11-13 用户定 b] **Debt 是地图对象**：有身份、有地图节点，挂在对齐线或共享对象上，有状态（open / claimed_paid / paid / waived / obsolete）。
3. [锁定·2026-11-13 用户定 c] 第一条 PR 提前做**最小 DialectScope**，只含第一期必需的字段，让“灯塔从第 1 项起编”这类约定能被机器读到。
4. [已确认] DomainPayload 包裹 SourcePayload（实现：untagged 包裹，存储形状不变，见 S2.1）；SemanticEntity 只开 concept / declaration / theory / problem_schema；Declaration 扩展；Alignment 是有修订的实体，不设 `same_as`；复用 TrustRecord；id 不透明，由 `(change_set_id, local_ref)` 派生；接受 ≠ 提升可信度或对齐状态；R/D/T/X 只作派生视图。
5. [已确认] **只有确定性检查阻塞**；数学判断只生成 Debt 或审核项。
6. [锁定·S13-1] **语义层对象允许 Agent 提议 retire**（选项 B），仍只是提案，须用户接受；来源层只放开**书内关系**（`source_relation`）的 retire（2026-11-23 用户改定，见 S4.4），来源单元和原文证据的 retire 仍禁止 Agent 提议。Debt 的 `paid` / `waived` 只能由用户设置，Agent 最多写 `claimed_paid`。
7. [锁定·S13-3] `TrustRecord.alignment` 只由对齐状态按固定映射派生，任何写入口都不能直接写它。
8. [锁定·S13-8] mathlib 参照基线三态：`unchecked`（Agent 可写）/ `confirmed`（只由服务端在本机 Lean profile 的 mathlib 源码或 Loogle 中查到该名字后写入，并记录 mathlib 版本）/ `not_found`（服务端查过、没有）。没有 profile 时保持 `unchecked`。提供重新核对入口（后端函数 + Desktop 按钮 + CLI 命令）。
9. [锁定·S13-7] 学习视图标签「别的材料里见过」由对齐线自动计算；另有「新的」「新约定」和未还清账目汇总。另已接入用户本地研读进度，独立于地图与对齐推导标签（S9.1）。

**不做**：proof / method_pattern / mathematical_object 三种实体；FormalArtifact；TheoryAdapter；RepresentationBinding、ProofContext；R/D/T/X 对象；Expression AST；跨项目命名空间；自动对齐；自动还清 Debt。

---

## S1. 白话术语表（与教程分镜共用）[实现]

| 领域对象 / 字段 | 白话（地图、审核页、教程统一用） | 一句解释 |
|---|---|---|
| SourceSpan | 原文片段 | 书上这一段在哪儿 |
| SourceSemanticUnit | 来源单元 / 来源卡片 | 书里的一条定义、定理或习题 |
| SourceUnitRelation | 书内关系 | “这段证明那条”“这条提示那题” |
| SemanticEntity · concept | 概念 | 大家都在说的那个东西 |
| SemanticEntity · declaration | 精确说法（铭牌） | 带前提、带变量范围的那一句 |
| SemanticEntity · theory | 理论 | 共享对象的专题书架：“这几个概念和定理大概是哪一块儿的” |
| SemanticEntity · problem_schema | 题型 | 一族题，带参数 |
| `conventions` / `mathlib_baseline` | 约定注记 / 参照基线 | “本对象按 F₀ = 0 写，同 mathlib `Nat.fib`；不表示哪本书更正统” |
| Alignment | 对齐线 | 这段话说的就是那个共享对象，以及哪里不一样 |
| relation = expresses | 说的就是它 | |
| relation = specializes | 特例 | 例：“特例：灯塔的第 n 条 ＝ 共享的第 n+1 条” |
| relation = overlaps_with | 部分重合 | 例：“部分重合：灯塔没有第 0 项” |
| relation = generalizes / instance_of / representation_of / logically_equivalent / definitionally_equivalent / exact_realization / notation_for / incompatible_with | 推广 / 是…的一例 / 换了一种表示 / 互相推出 / 定义展开后一样 / 同一结构的实现 / 只是记号 / 互不相容 | |
| `parameter_map` | 第几条对第几条 | **命题参数**（如 Cassini 的 n）的对应 |
| `term_index_map` | 数列逐项对齐 | 数列**项下标**的对应；`index_shift = 0` 时说“f_k = F_k，数列没有错开” |
| `lost_information` | 对不上的部分 | “灯塔这里没有” |
| Debt（地图对象） | 一笔账 | 还欠一个证明或检查；状态：未还清 / 待确认已还 / 已还清 / 已豁免 / 已失效 |
| DialectScope | 约定卡 | 这本书 / 这一节的编号和叫法约定 |
| TrustRecord | 可信度徽章 | 分好几项，不是一个分数 |
| change set / 接受 | 提案批次 / 接受 | 接受 = 写进地图 ≠ 证明正确 |
| 审核项（proposal diagnostics `warn` / `info`） | 审核项 | 审核页上提醒用户留意的问题，不阻塞 |

**措辞约束** [实现]：凡涉及 `parameter_map` 的展示一律说“第 n 条 ↔ 第 n+1 条”，不得说“下标平移”“数列错开”；`term_index_map.index_shift = 0` 时必须同时展示“数列逐项对齐”。（来源：小黄 2026-11-13 复核意见）

---

## S2. 领域模型新增 [已确认范围 / 实现字段]

### S2.1 DomainPayload

```rust
// crates/mathscape-domain/src/semantic/mod.rs [实现]
#[serde(untagged)]   // 不加 layer 标签：两边都用 payload_kind 区分，SQLite 中已有的来源对象原样可读
pub enum DomainPayload {
    Source(SourcePayload),        // 现有，原样包裹
    Semantic(SemanticPayload),    // 新增
}
#[serde(tag = "payload_kind", content = "payload", rename_all = "snake_case")]
pub enum SemanticPayload {
    SemanticEntity(SemanticEntity), // payload_kind = "semantic_entity"，EntityKind::SemanticEntity
    Alignment(Alignment),         // EntityKind::Alignment（PayloadShape::Entity，见 S2.4）
    Debt(DebtRecord),             // payload_kind = "debt"，EntityKind::Debt
    DialectScope(DialectScope),   // EntityKind::DialectScope
}
pub type DomainEntity = EntityEnvelope<DomainPayload>;
```

- 四个 `EntityKind` 在 `entity.rs` 中**已存在**，不新增枚举值。
- `EntityEnvelope::new` 的 kind / shape 校验对 `DomainPayload` 同样适用；SQLite 行与 API DTO 不得绕过 checked constructor（domain README）。
- 现有 `SourceEntity = EntityEnvelope<SourcePayload>` 保留为别名，存量代码逐步迁移 [实现]。

### S2.2 SemanticEntity

```jsonc
{
  "semantic_kind": "concept | declaration | theory | problem_schema",
  "home_theory": "<semantic-entity id | $new:…> | null",   // 仅 theory 必须为 null；其余必填，且允许后续 edit 迁移
  "preferred_labels": [ { "lang": "zh", "label": "Cassini 恒等式" },     // 必须同时有 zh 和 en，与材料语言无关
                        { "lang": "en", "label": "Cassini's identity" } ],  // lang 只用 "zh" / "en"
  "aliases": ["Cassini's identity", "Simson identity"],      // 可选：中英文同义检索词（尤其推荐给 theory 填写）
  "plain_label": "精确说法：Cassini 恒等式（对一切 n ≥ 1）",  // 可选，Agent 补充；展示以前端模板为准（S9.1）。按界面语言取名：plain_label 只在它的语言（含汉字为中文，否则为英文）下使用，否则用该语言的 preferred_labels
  "conventions": [                                           // 决定 a：约定注记
    { "key": "sequence_index_origin", "subject": "F", "value": 0,
      "text": "F₀ = 0，F₁ = 1，从第 0 项起编（同 mathlib Nat.fib）", "basis": "mathlib" } ],
  "mathlib_baseline": {                                      // 决定 a：参照基线；无对应时 decl = null
    "decl": "Int.fib_succ_mul_fib_pred_sub_fib_sq",
    "module": "Mathlib.Data.Int.Fib.Lemmas",
    "relation_hint": "specializes",          // 共享对象相对 mathlib 声明的关系，取 AlignmentRelation 子集
    "note": "mathlib 对一切整数 n 成立；共享对象取 n ≥ 1 的部分",
    "status": "unchecked | confirmed | not_found",
    "checked": null | { "mathlib_version": "…", "profile_id": "…", "method": "mathlib_source | loogle",
                        "module": "Mathlib.Data.Int.Fib.Lemmas", "location": "Mathlib/Data/Int/Fib/Lemmas.lean:28" } },
  "declaration": { /* S2.3，仅 declaration */ },
  "problem_schema": { /* S2.3，仅 problem_schema */ },
  "description": "string | null"            // concept 可用
}
```

- `conventions[].key` 受控词表：`sequence_index_origin`、`notation`、`terminology`、`baseline`、`other` [实现]。
- `mathlib_baseline.status` 三态 [锁定·S13-8]：
  - `unchecked`：Agent 只能写这个值，且不得带 `checked`；共享对象在 mathlib 里本来就没有对应时，`decl = null`、状态仍是 `unchecked`，在 `note` 里说明。
  - `confirmed`：只能由服务端写入（`record_mathlib_baseline` 操作，Agent 无法编译出它）。服务端在本机 Lean profile 的 mathlib 源码里按“命名空间 + 声明名”确定性查找（或 Loogle），查到后写 `confirmed`，并在 `checked` 里记录 mathlib 版本、profile、模块和文件行号。
  - `not_found`：服务端查过这个 profile，没有该名字。
  - 本机没有 Lean profile，或 profile 未就绪时：**不改状态**，保持 `unchecked`，核对入口返回“不可用”的原因。
  - **重新核对入口**：后端函数 `mathscape_mcp::mathlib_baseline::recheck_mathlib_baselines`（`crates/mathscape-mcp/src/mathlib_baseline.rs`；Desktop 命令 `recheck_mathlib_baselines` 调用同一入口）、审核页 / 学习视图上的「重新核对 mathlib 名称」按钮、CLI `mathscape mathlib-baseline recheck --workspace <path>`。核对结果以普通地图提交写入（新 revision、可回溯），作者是 `system:mathlib-baseline`。
  - **基线引用不是证明，也不提升 proof 或 alignment 可信度。**`confirmed` 只说明“这个名字在你这份 mathlib 里存在”。
- 共享对象不占有页码，也不带 `source_spans`（EMIR 不变量 9）。它和来源的连接**只走对齐线**（不变量 11）。

### S2.3 Declaration 扩展与 problem_schema 扩展

```jsonc
"declaration": {
  "declaration_kind": "definition | axiom | theorem | lemma | proposition | conjecture",
  "binders": [ { "name": "n", "type": "ℕ", "role": "universal | index | parameter" } ],
  "assumptions": [ { "text": "$n\\ge 1$", "format": "markdown+tex", "evidence_spans": ["<span id>"] } ],
  "statement":  { "text": "…", "format": "markdown+tex", "evidence_spans": ["…"], "note": "在 ℤ 中计算" } | null,
  "definiens":  { …同上… } | null,          // definition 必填 definiens，其余必填 statement
  "uses_entities": ["<semantic-entity id>"],
  "concept": "<concept id> | null"          // 可选：这条精确说法属于哪颗概念
}
"problem_schema": {
  "parameters":  [ { "name": "k", "type": "ℕ", "role": "parameter" } ],
  "assumptions": [ …结构化文本… ],
  "task":        { …结构化文本… },
  "known_instances": [ { "k": 6, "label": "8×8 → 5×13" } ],
  "uses_entities": ["…"]
}
```

- statement 是**结构化文本**，没有表达式 AST [已确认]；`evidence_spans` 是**措辞来源证据**，不表示归属（[锁定·S13-4]）。
- **理论（`theory`）的定位**：理论保持扁平（`theory` 本身 `home_theory = null`，不建父子树，也不绑定外部分类编码），定位为共享对象的**专题书架**（尺度类似课本一章/一个专题，如「线性递推数列」「数列极限」），只回答“这几个概念和定理大概是哪一块儿的”。每条精确说法的前提、变量范围和约定由对象自身记录，因此换书架不改变对象本身的数学含义。
- **身份字段**：`semantic_kind`、`declaration_kind`、`binders`、`assumptions`、`statement`、`definiens`、`parameters`、`task`、`conventions[].value`。改变它们就是另一条精确说法，必须**新建**，不能 edit（S4.3）。`home_theory` 与 `aliases` 可 edit，以便随着地图增长把对象平滑迁移到更合适的理论书架。

### S2.4 Alignment（有修订的实体）

```jsonc
{
  "source": "<source-unit id>",                 // 第一期只允许来源单元（EMIR 还允许 LocalSymbol / SemanticEntity，暂不开）
  "target": "<semantic-entity id>",
  "relation": "<AlignmentRelation>",            // EMIR §8.2 的 11 种；不含 same_as
  "source_context": { "dialect_scope": "<dialect-scope id>" } | { "binding": "uncontextualized", "reason": "…" },
  "target_context": "<theory id>",
  "parameter_map": [ { "source": "n", "target": "n", "role": "statement_parameter | problem_parameter",
                       "map": "n_共享 = n_灯塔 + 1", "source_range": "n_灯塔 ≥ 1", "target_range": "n_共享 ≥ 2", "note": "…" } ],
  "term_index_map": [ { "source": "f_k", "target": "F_k", "index_shift": 0, "valid_for": "k ≥ 1", "note": "…" } ],
  "required_assumptions": [ { "text": "f_k = F_k（k ≥ 1）", "debt": "<debt id> | null" } ],
  "lost_information": [ { "short": "缺共享的 n = 1", "claim": "…", "direction": "target_has_source_lacks | source_has_target_lacks", "see_also": "<id> | null" } ],
  "evidence_spans": ["<span id>"],              // 至少 1 条
  "status": "<AlignmentStatus>",
  "map_label": "string | null",                 // 可选；以前端模板为准（S9.1）
  "plain_note": "string | null"
}
```

- `parameter_map` 与 `term_index_map` **分开存**：前者是“第几条对第几条”，后者是“数列第几项对第几项”。这是 EMIR `binder_map` / `symbol_map` 在第一期的具体化 [实现]，用来从结构上避开“把移动命题参数说成数列错开”的误读。
- `lost_information` 先内嵌，不另建 Claim 对象 [锁定·S13-5]。
- `PayloadShape::Entity`：对齐线是**可修订、可单独审查和撤回**的实体，在地图上画成边（EMIR §17 “Alignment 是图边还是实体节点”：第一期定为实体，投影为边）[实现]。
- **status** 分三组 [实现]：
  - Agent 可写：`unmatched`、`retrieved_candidate`、`context_checked`、`partially_aligned`、`ambiguous`、`disputed`、`incompatible`；
  - 需证据、第一期不开放：`formally_related`（须附 Lean 检查产物；Lean 成功 ≠ 忠实）；
  - 只能由用户或系统写：`semantically_reviewed`、`accepted`（用户在审核页显式确认，**不是**接受提案的副作用），`rejected`、`superseded`（系统）。
- TrustRecord 的 `alignment` 轴由 status **固定映射**得出，不单独写 [锁定·S13-3]（实现：`AlignmentReviewStatus::trust_axis()`，每次写对齐线时由服务端重算）：unmatched → unmatched；retrieved_candidate / context_checked / partially_aligned / ambiguous → candidate；semantically_reviewed → reviewed；accepted → accepted；disputed / incompatible → disputed。

### S2.5 Debt（地图对象）[锁定·b / 字段实现]

```jsonc
{
  "debt_kind": "parse_debt | scope_debt | typing_debt | assumption_debt | alignment_debt | formalization_debt | proof_debt",
  "attached_to": "<alignment id | semantic-entity id>",
  "status": "open | claimed_paid | paid | waived | obsolete",
  "obligation": "证明 $f_k = F_k$ 对一切 $k\\ge 1$ 成立",
  "quantifier": "∀ k ≥ 1",                       // primer §4：写明量词
  "failure_mode": "theorem | statement | route",  // primer §4：不还清会坏在哪
  "failure_note": "若不成立，灯塔的三条对齐都不再适用",
  "evidence_spans": ["…"],
  "paid_by": [ { "ref": "<id>", "note": "…" } ],  // claimed_paid / paid 时必填
  "payoff_hint": "string | null"
}
```

- **消费者**（哪些对象依赖这笔账）不存在 Debt 里，而是由各对齐线的 `required_assumptions[].debt` **反查**。这样依赖方向始终是“后提交的引用先提交的”，不会让 Debt 反过来依赖后续 change set [实现]。
- **状态迁移**：

  | 从 → 到 | 谁 | 条件 |
  |---|---|---|
  | （新建）→ open | Agent / 用户 | — |
  | open → claimed_paid | Agent（edit） | 必须带 `paid_by`，引用活动对象 |
  | claimed_paid → paid | **只能用户**（审核页“确认已还清”） | — |
  | open / claimed_paid → waived | **只能用户** | 填理由 |
  | 任意 → obsolete | 系统 | `attached_to` 不再活动时自动标记并退役该 Debt，在预览中列出；普通 edit 产生新 revision 不触发此迁移 |
  | claimed_paid → open | Agent / 用户 | 撤回声明 |

- **与 P2 §3.3 提案 Debt 的关系**：P2 §3.3 的 `validation / unresolved / agent_declared` 改称**提案诊断**，仍挂在 change set version 上、不进地图。地图 Debt 是本节的新对象。审核页把两者分开显示：前者叫“审核项”，后者叫“一笔账” [实现]。

### S2.6 最小 DialectScope [锁定·c / 字段实现]

```jsonc
{
  "label": "《灯塔》§2.4 的约定",
  "anchor_unit": "<source-unit id>",           // 通常是 section 单元
  "applies_to": "anchor_subtree",              // 第一期唯一取值：锚点单元及其 parent 链下的全部后代
  "parent_scope": null,                        // 第一期固定 null（不做继承树）
  "introduced_by_unit": "<source-unit id>",    // 约定出现在哪条单元里
  "conventions": [
    { "key": "sequence_index_origin", "subject": "f", "value": 1,
      "text": "本书的下标一律从 1 开始，不使用第 0 项",
      "explicitness": "explicit | inherited | conventional | inferred",
      "evidence_spans": ["<span id>"] } ]
}
```

- 第一期**不**做：LocalSymbol / LocalAssumption 对象、notation_rules、继承树、`effective_context_hash` 的去重语义（服务端仍按 `(anchor_unit, conventions)` 计算 hash，作为驻留键）。
- **不改来源单元**：`SourceSemanticUnit.dialect_binding` 在第一期保持原值；“某单元生效的约定卡”由 `anchor_subtree` **派生查询**得出 [实现；何时回写见 §S13 仍待决的第 1 条]。
- `explicitness = inferred / conventional` 的约定，按 EMIR §6.3 不得在对齐时自动视为已确认。审核页标“推断”。
- 对齐线的 `source_context.dialect_scope` 必须指向一张覆盖 `source` 单元的约定卡；不覆盖时只给 `warn`（S5.2）。

---

## S3. id 规则 [已确认 / 前缀实现]

| 对象 | id |
|---|---|
| change set | `mathscape:change-set/sha256(investigation_id ∖0 request_id)`（现行 `resolve_version`） |
| 新建语义对象 | `mathscape:<kind>/sha256(change_set_id ∖0 local_ref)`（现行 `generated_id`），`<kind>` ∈ `semantic-entity`、`alignment`、`debt`、`dialect-scope` |
| source span | 不变，按内容确定（P2 §4.2.5） |

- id 不透明；可读名称只放在 `preferred_labels` / `plain_label` / `label` 中。
- 同一 change set 各 version 中同名 `local_ref` 得到同一 id，所以修订后依赖仍可解析（P2 §4.2.2）。
- 仓库测试里出现过 `mathscape:semantic/…`（`crates/mathscape-graph/src/projection.rs` 测试），实现时需要统一。

---

## S4. `propose_changes` 扩展

### S4.1 输入（在 P2 §4.2.1 的基础上增加 kind）

```jsonc
{ "request_id": "…", "supersedes": { … } | null, "rationale": "…",
  "target_object": "<local_ref | 已有 id>",                    // 新增，S8
  "existing_refs": [ … ],
  "proposed_objects": [
    { "local_ref": "e.cassini", "kind": "semantic_entity", "op": "create", "payload": { /* S2.2 */ } },
    { "local_ref": "a.yi.thm",  "kind": "alignment",       "op": "create", "payload": { /* S2.4 */ } },
    { "local_ref": "d.yi.thm.forward", "kind": "debt",      "op": "create", "payload": { /* S2.5 */ } },
    { "local_ref": "ds.yi",     "kind": "dialect_scope",   "op": "create", "payload": { /* S2.6 */ } },
    { "local_ref": "a.yi.thm",  "kind": "alignment",       "op": "edit",
      "target_id": "<id>", "expected_revision": "<rev>", "changes": { /* AlignmentChanges */ } }
  ],
  "proposed_relations": [ /* 仍只有 source_relation */ ],
  "unresolved": [] }
```

- 语义对象全部放在 `proposed_objects`（包括画成边的对齐线），`proposed_relations` 仍只有书内关系 [实现]。
- 来源 change set 可以附带 `dialect_scope`（夹具 `cs.src-yi` 就是这样）。

### S4.2 可编译范围（P2 §4.2.3 表的延伸）

| `kind` / `op` | 第一条 PR | 编译目标（新增 `UserChangeOperation`） |
| --- | --- | --- |
| `semantic_entity` / `create` | ✅ | `CreateSemanticEntity { object_id, draft }` |
| `semantic_entity` / `edit` | ✅（仅非身份字段） | `EditSemanticEntity`（`expected_revision` 必填） |
| `alignment` / `create` | ✅ | `CreateAlignment` |
| `alignment` / `edit` | ✅（不得改 `source` / `target`） | `EditAlignment` |
| `debt` / `create` | ✅ | `CreateDebt` |
| `debt` / `edit` | ✅（status 只能按 S2.5 的 Agent 路径） | `EditDebt` |
| `dialect_scope` / `create` | ✅ | `CreateDialectScope` |
| `dialect_scope` / `edit` | ✅（不得改 `anchor_unit`） | `EditDialectScope` |
| 语义对象 / `retire` | ✅（S4.4，选项 B） | `RetireObject`（现有，放宽到语义层） |
| `source_relation` / `retire` | ✅（S4.4，2026-11-23 用户改定） | `RetireObject`（写在 `proposed_relations` 或 `proposed_objects` 都收，存为前者） |
| `source_unit`、`source_span` / `retire` | ❌ | `operation_not_supported`（同 P2）；把来源单元的 id 当作关系退役 → `invalid_reference_kind` |
| 用户专用：确认对齐、Debt 已还清 / 豁免 | Desktop 按钮 | `SetAlignmentReview`、`SetDebtSettlement`（MCP 无法编译） |
| 服务端专用：mathlib 基线核对结果 | 核对入口 | `RecordMathlibBaseline`（MCP 无法编译） |
| 其余 `semantic_kind`（proof、method_pattern、mathematical_object） | ❌ | `kind_not_supported` |

### S4.3 edit 的字段白名单 [实现]

| 对象 | 可 edit | 不可 edit（改了就要新建） |
|---|---|---|
| SemanticEntity | `preferred_labels`、`aliases`、`plain_label`、`home_theory`（仅非 theory 对象）、`conventions`（只能增补说明，不能改 `value`）、`mathlib_baseline`（`status` 只能写 `unchecked`，不得带 `checked`）、`description`、`uses_entities` | S2.3 列出的身份字段；`conventions[].value` |
| Alignment | `relation`、`parameter_map`、`term_index_map`、`required_assumptions`、`lost_information`、`evidence_spans`、`status`（仅 Agent 可写的值）、`map_label`、`plain_note`、`source_context` | `source`、`target` |
| Debt | `status`（open ↔ claimed_paid）、`paid_by`、`obligation` 的措辞、`failure_note`、`payoff_hint` | `attached_to`、`debt_kind` |
| DialectScope | `label`、`conventions` | `anchor_unit` |

edit 一个**已接受**对象会产生新 revision；旧 revision 仍可解析（EMIR §3.2）。

### S4.4 retire [锁定·S13-1：选项 B]

P2 §4.2.3 锁定“任意 `retire` ❌ Agent 不可提议退役”。用户 2026-11-13 改定：**语义层**对象（共享对象、对齐线、Debt、约定卡）允许 Agent 提议 `retire`；来源层仍然禁止。

**2026-11-23 用户改定**：来源层放开**书内关系**（`source_relation`）的 `retire`。起因是 Agent 连错的书内关系只能 edit、不能撤，修不干净。来源单元（`source_unit`，退役会连带退役相连关系，留到第二步）和原文证据（`source_span`）仍然不能由 Agent 提议退役。

- 书内关系的写法：`{ "local_ref": "…", "kind": "source_relation", "op": "retire", "target_id": "<关系 id>", "expected_revision": "<rev>" }`，只带这两个字段。放在 `proposed_relations` 或 `proposed_objects` 都接受（两处形状相同），服务端统一存到 `proposed_relations`。
- 书内关系的 create / edit 仍只能放 `proposed_relations`；放进 `proposed_objects` 报 `wrong_slot`，报错里写明该放哪。
- 退役一条书内关系没有连带对象：两端的来源单元和证据 span 不动。

- 写法：`{ "local_ref": "…", "kind": "<语义 kind>", "op": "retire", "target_id": "<已接受对象 id>", "expected_revision": "<rev>" }`。
- 它仍然只是提案，须用户接受；接受前地图不变。
- 受“禁止非法悬挂”约束（S5.1 第 12 条）：仍有活动对齐线指向的共享对象不能单独退役，要么一并退役那些对齐线，要么先改它们。
- 退役一条对齐线或共享对象时，挂在它上面的 Debt 由系统自动标 `obsolete` 并随之退役，预览的“受影响对象”里逐条列出。

### S4.5 引用规则与依赖闭包

- 引用写法沿用 P2 §4.2.6：`$new:<local_ref>`（本 version 新建项）、正式或暂存的稳定 id；兼容期的裸 `local_ref` **不适用于**语义对象（语义对象一开始就只接受 `$new:`）[实现]。
- 新增的引用位置：`home_theory`、`declaration.uses_entities`、`declaration.concept`、`problem_schema.uses_entities`、各结构化文本的 `evidence_spans`、`source`、`target`、`target_context`、`source_context.dialect_scope`、`required_assumptions[].debt`、`lost_information[].see_also`、`attached_to`、`paid_by[].ref`、`anchor_unit`、`introduced_by_unit`。
- **引用种类约束**（确定性，阻塞）：`source` → source-unit；`target` → semantic-entity；`home_theory` / `target_context` → `semantic_kind = theory`；`dialect_scope` → dialect-scope；`debt` → debt；`attached_to` → alignment 或 semantic-entity；`anchor_unit` → source-unit；`evidence_spans` → source-span。
- **跨 change set 依赖**：完全沿用 P2 §4.2.8。引用另一个 change set 的暂存对象即形成依赖边 `B → A`，接受 B 时 A 须已接受或同批接受；A 被 supersede 后 B 转 `blocked`（`dependency_superseded`），由 Agent 读回后重提；依赖图不得成环。夹具的依赖图：`cs.fib → {src-jia, src-yi}`；`cs.qpow / cs.cassini / cs.puzzle → {src-jia, src-yi, fib}`，无环。
- 语义 change set 引用来源 span 时，可以直接写 span id（形成依赖），也可以自带一条 `CreateSourceSpan`（id 由内容决定，自动去重，不形成依赖）。夹具用的是前者。

---

## S5. 校验：阻塞的只有确定性检查 [已确认原则 / 码实现]

### S5.1 阻塞（`validation` 诊断 → version `blocked`）

| # | 检查 | 失败码 |
|---|---|---|
| 1 | kind / op 在 S4.2 白名单；`deny_unknown_fields`；`semantic_kind` 在四种之内 | `kind_not_supported` / `operation_not_supported` / `invalid_arg` |
| 2 | 引用闭合（P2 §4.2.4 第 2 条） | `dangling_new_ref` / `dangling_staged_ref` |
| 3 | 引用种类约束（S4.5） | `invalid_reference_kind` |
| 4 | 必填字段：每条对齐线至少 1 条 `evidence_spans`；definition 有 `definiens`，其余 declaration 有 `statement`；非 theory 有 `home_theory`；Debt 有 `quantifier` 和 `failure_mode`；约定卡至少 1 条约定且每条有证据 | `missing_required_field` |
| 5 | `relation` ∈ EMIR 11 种；`same_as` 一律禁止 | `invalid_relation` / `same_as_forbidden` |
| 6 | Agent 自设终态：TrustRecord 任何轴；Alignment.status ∈ {semantically_reviewed, accepted, formally_related, rejected, superseded}；Debt.status ∈ {paid, waived, obsolete}；`mathlib_baseline.status` ≠ `unchecked` 或带 `checked` | `forbidden_trust_claim` / `forbidden_alignment_status` / `forbidden_debt_status` / `forbidden_baseline_status` |
| 7 | edit 改了身份字段或禁止字段（S4.3） | `identity_field_edit` |
| 8 | edit / retire 的 `expected_revision` ≠ 当前 revision | `revision_conflict`（沿用 P2 规划器的码） |
| 9 | `claimed_paid` 无 `paid_by`，或 `paid_by` 指向非活动对象 | `missing_required_field` / `dangling_staged_ref` |
| 10 | `term_index_map.index_shift`、`conventions[].value` 等结构化字段类型错误；`key` 不在受控词表 | `invalid_arg` |
| 11 | P2 原有的全部检查（span、`unused_span`、依赖无环、最终图校验、幂等） | 同 P2 |
| 12 | 非法悬挂：最终图里有活动对象指向已退役对象 | `inactive_or_invalid_reference` |

另有两条规划器级的作者检查（不是 propose 预检，而是任何写路径都必经的结构约束）：用户专用操作（`SetAlignmentReview`、`SetDebtSettlement`）的作者是 `agent:*` 时阻塞为 `user_only_operation`；服务端专用操作 `RecordMathlibBaseline` 的作者不是 `system:mathlib-baseline` 时阻塞为 `server_only_operation`，Desktop 的地图编辑命令也直接拒收它。MCP 从不编出这三种操作。

### S5.2 不阻塞：数学判断类 → 地图 Debt 或审核项

“审核项”就是 `warn` / `info` 诊断，在审核页显示，可以“反馈给 agent”（S9.2）。服务端**不判断数学对错**，只做形式上的提醒。

| 情形 | 处理 | 码 |
|---|---|---|
| `specializes` / `generalizes` 没有 `parameter_map` 或 `lost_information` | 审核项 | `warn: relation_detail_missing` |
| `overlaps_with` 没有 `lost_information` | 审核项 | `warn: overlap_scope_missing` |
| 关系需要证书（EMIR §8.2 表：specializes 需前向证书、logically_equivalent 需双向……），但对齐线上没有挂 alignment_debt，`required_assumptions` 也没指向任何 Debt | 审核项（建议 Agent 补一笔账） | `warn: certificate_debt_suggested` |
| `source_context.dialect_scope` 不覆盖 `source` 单元，或缺约定卡 | 审核项 | `warn: dialect_scope_mismatch` / `info: uncontextualized` |
| 约定卡的约定是 `inferred` / `conventional` | 审核项 | `info: inferred_convention` |
| 共享对象写了 `mathlib_baseline.decl`，状态是 `unchecked` | 审核项（提醒接受后可用核对入口确认） | `info: mathlib_baseline_unchecked` |
| 理论对象未写 `aliases` 同义检索词 | 审核项（提醒补几个中英文别称便于后续检索复用） | `info: theory_aliases_missing` |
| 理论名称带有 `=`、`$`、`\` 等具体公式符号 | 审核项（提醒理论应按一类专题命名，不要写具体式子） | `warn: theory_name_too_specific` |
| 同一来源单元对同一共享对象有两条活动对齐线 | 审核项 | `warn: duplicate_alignment` |
| 共享对象的 `preferred_labels` 缺少 `zh` 或 `en`（`lang` 只认这两个值，`zh-CN`、`en-US` 等不算） | 审核项（共享对象一律中英双名，不随材料语言） | `warn: label_lang_missing` |
| theory / concept 的某个名称或别名，折叠全角、大小写、空格和标点后与另一个活动的同类对象相同 | 审核项（提醒可能重复，列出已有对象 id；是否同一个由用户判断） | `warn: possible_duplicate_name` |
| concept / declaration 的 `mathlib_baseline.decl` 与另一个活动的同类对象相同 | 审核项（同上） | `warn: duplicate_mathlib_decl` |
| 共享对象（declaration / problem_schema 的结构化文本）或表示核（carrier / operations / invariants_and_domain）里出现书内编号：裸括号编号 `(83)` / `（80）`（不含函数参数与上标），或「定理 8」「式 3」「Theorem 2」 | 审核项（列出命中的编号；跨书共享对象应自包含写出被引用的数学内容）[2026-12-09] | `warn: book_local_numbering` |
| declaration 的某个 `branches[].conclusion` 里没有数学式（无 `$` / `\(` / `\[` / `\begin`） | 审核项（分支结论应是实质数学命题；不覆盖的情形只写进 `exclusions`）[2026-12-09] | `warn: branch_conclusion_without_formula` |
| 表示绑定 `symbol_map[].target_expr` 里没有数学式 | 审核项（target_expr 应是目标载体中的数学表达式，不要只写名词）[2026-12-09] | `warn: target_expr_not_math` |
| 本提案新建的 `section` 来源单元，其本提案新建的原文片段都不是 Markdown 标题 | 审核项（可能截取正文句子充当章节锚点）[2026-12-09] | `info: section_anchor_not_heading` |
| 共享 declaration 未写 `sequence_index_origin` 之类约定，而文本涉及下标 | 不检测（服务端不解析数学） | — |
| 关系选得对不对、映射对不对、对不上的部分有没有写全 | **用户审核 + Debt**，服务端不检查 | — |

---

## S6. supersedes 修订规则 [沿用 P2 / 本文补充]

1. change set 层：完全沿用 P2 §4.2.4。Agent 以 `supersedes{change_set_id, version, proposal_fingerprint}` 提交新 version；指纹不匹配则 `supersede_conflict`；旧 version → `superseded`；同 `local_ref` 得到同一 id。
2. 对象层：**暂存**对象的修订 = change set 的新 version（对象 id 不变，内容随 version 变）；**已接受**对象的修订 = `edit` 产生新 revision（S4.3），旧 revision 可解析。
3. 对齐线的典型路径（夹具 `revision_history`）：用户在对话里反馈“灯塔没有第 0 项”→ Agent `get_change_set` 读回 → 双方同意 → Agent 以 supersedes 提交 v2，把 `definitionally_equivalent` 改成 `overlaps_with`，补上 `lost_information`。审核页显示 v1 / v2 的差异。
4. 依赖者：A 被 supersede 后，依赖 A 的 B 转 `blocked`（`dependency_superseded`），**不自动改指**（P2 §4.2.8 R5）。夹具里 `cs.fib` v2 先于 `cs.qpow` 等提交，所以没有触发。
5. Debt 跟随：对齐线新 revision 若删除了某个 `required_assumptions[].debt` 引用，被删的 Debt 不自动关闭；若对齐线被退役，挂在它上面的 Debt → `obsolete`（系统，预览中列出）。

---

## S7. 接受语义 ≠ 可信度 [锁定，沿用 P2 §5]

- 接受 = 把 change set 编译成 `UserChangeRequest`，经现有 plan/commit 管线写入；对象 `lifecycle = active`。
- 接受**不**改变：TrustRecord 各轴；`Alignment.status`（仍是 `retrieved_candidate` / `partially_aligned` 等）；`Debt.status`（仍是 `open`）；`mathlib_baseline.status`。
- 提升对齐状态（→ `semantically_reviewed` / `accepted`）、确认还清（→ `paid`）、豁免（→ `waived`）都是**另外的、显式的用户动作**，各自留痕（谁、何时、依据）。不是“接受提案”的副作用。
- 审核面板固定提示：「接受只表示写入地图，不代表数学上已验证」（P2 §5.5）。
- 写入顺序（P2 §4.2.7 的延伸）[实现]：`CreateSourceSpan` → 来源单元（父在前）→ 书内关系 → `CreateDialectScope` → `CreateSemanticEntity`（theory 在前，再按 `home_theory` / `uses_entities` 拓扑序）→ `CreateAlignment` → `CreateDebt`；edit 跟在对应 create 层之后；同层按 id 排序；整批一个事务。

---

## S8. 约定：每个 change set 围绕一个目标对象 [实现]

- 输入新增 `target_object`（本 version 的 `local_ref` 或已有 id），审核页标题以它为准，例如“提案：Cassini 恒等式”。
- 一个语义 change set = **一个目标共享对象** + 它的**必要上下文**（它的理论 theory、它的 concept，第一次出现时）+ **连到它的对齐线** + **挂在这些对齐线或该对象上的 Debt**。
- 来源 change set 以 section 单元为目标，可以附带该节的约定卡。
- 不满足时只给审核项（`info: multi_target_change_set`），不阻塞（确定性可判，但这是组织建议而不是正确性要求）。
- 夹具的 6 个 change set：`jia.u.sec`、`yi.u.sec`、`e.fib`（附 `e.theory`、`e.fib_def`）、`e.qpow`、`e.cassini`、`e.puzzle`。
- 好处：用户可以先接受“Fibonacci 数列”，对 Cassini 那批单独讨论、单独修订，修订不会牵连无关对象；代价是依赖边变多（§S13 第 9 条）。

---

## S9. 展示要求 [实现]

### S9.1 地图

- **节点**：概念（星光 `#e8f1ff`）、精确说法铭牌、题型卡、理论背景；约定卡挂在 section 来源卡片上（书封展开）；Debt 为暗金虚线小标签（`#c9a86a`），挂在对齐线中点或对象角上，状态文字常显（“未还清 / 待确认已还 / 已还清”），已还清改为金色实线框（`#ffd89a`），与动画一致。
- **对齐线**：连线色 `#9eb6ff`。暂存为虚线，已接受为实线；**线型只表示是否已接受，不表示可信度**。可信度看徽章。
- **白话标签**由前端模板生成，Agent 给的 `map_label` 只作备选：
  - expresses →「说的就是它」；有非恒等 `parameter_map` 时加「：灯塔的 n 对应题型的 k = n+1」这类说明
  - specializes / generalizes →「特例 / 推广」；有 `statement_parameter` 映射时加「：〈书〉的第 n 条 ＝ 共享的第 n+1 条」
  - overlaps_with →「部分重合：」+ `lost_information[0].short`
  - 有 `term_index_map.index_shift = 0` 时，悬浮卡加一行「数列逐项对齐：f_k = F_k」
  - 禁用词：平移、错开、滑动（S1 措辞约束）
- **学习视图**（派生，教程镜 11）[锁定·S13-7]：选定一份材料（来源）后，对其中每个来源单元：
  - 它的对齐目标若还被**其他材料**的来源单元对齐（对齐线均为活动、未退役），标「别的材料里见过」，并列出是哪份材料；`lost_information` 非空时附“只差：…”；
  - 没有其他材料对齐到同一共享对象的，标「新的」；
  - 本材料的约定卡标「新约定」（例如“下标从 1 开始”）；
  - 底部汇总挂在本材料相关对齐线 / 共享对象上的未还清账目数（open + claimed_paid）。
  - 上述标签只计算、不写入地图对象。用户另可设置 `unread` / `studying` / `mastered`（未读 / 在读 / 已掌握），经 Desktop `set_study_marks` 存入 `study_marks`（migration 25）。这是用户本地进度，不产生地图 revision，不替代「别的材料里见过」。

### S9.2 审核页

- 总览按目标对象分组，列出：共享对象（白话名 + 约定注记 + 参照基线状态）、对齐线（白话标签 + 两端标题）、地图 Debt（量词、失败方式、状态）、约定卡，以及**审核项**（S5.2）。不显示 JSON。
- 对齐线详情并排显示：来源原文（按 span 高亮 + KaTeX）| 共享对象的精确说法 | 参数对照表（第几条 ↔ 第几条）| 数列项对照（index_shift）| 对不上的部分。
- **「反馈给 agent」按钮**：每个审核项、每条对齐线、每笔账、每张约定卡都有。点击后向对话输入框插入一段引用（不自动发送），格式：
  ```text
  > [审核项] 提案「Cassini 恒等式」v2 · 对齐线 a.yi.thm（特例：灯塔的第 n 条 ＝ 共享的第 n+1 条）
  > id: mathscape:alignment/d1d5…  · 码: warn:relation_detail_missing
  ```
  用户补一句意见后发送。Agent 据此 `get_change_set` 读回并用 supersedes 修订（S6.3）。按钮只拼引用文本，不改提案状态。
- 底栏保留「接受本提案」「丢弃本提案」，以及固定提示条（S7）。对齐状态提升和 Debt 确认还清是**对象级**按钮，与“接受本提案”分开。

---

## S10. 动画元素 ↔ 领域对象

| 小紫动画中的元素 | 领域对象 | 第一条 PR 后 |
|---|---|---|
| 续集预告的两本书 | SourceArtifact + SourceSemanticUnit | ✅ |
| 预告里的候选虚线 | Alignment（暂存或 `retrieved_candidate`） | ✅ |
| “这道题自己的小网”中的来源锚点 | SourceSemanticUnit | ✅ |
| 一笔 Debt：“对一切 n，差恰为 ±1” | Debt（`d.puzzle.all_k`，挂在题型上，open） | ✅（决定 b） |
| Debt 已偿还（虚线变金色实线） | Debt `paid`（用户确认；Agent 先提 `claimed_paid`，`paid_by = e.cassini`） | ✅ 状态；“由 D 还清”的 D 对象要等 R/D/T/X |
| Cassini 青色六边形徽章 | declaration `e.cassini` | ✅ 铭牌；挂在矩阵 R 星上要等 R/D/T/X |
| 四颗 R 星（拼图、递推、矩阵、特征基） | RepresentationCore（派生视图） | ⏳ |
| T 线和证书、D 箭头、守卫圈、X 招式卡、失败见证 | Transport / Inference / guard / Macro | ⏳ |
| 拼图 8×8 → 5×13 | problem_schema `e.puzzle` 的 `known_instances[k=6]` | ✅ |
| 预告旁白“一本从 F₀ = 0 开始，一本从 F₁ = 1 开始” | DialectScope `ds.jia` / `ds.yi`（`sequence_index_origin` = 0 / 1） | ✅（决定 c） |
| 预告旁白“矩阵的下标也不一样” | `a.yi.lem` 的 `parameter_map`（第 n 条 ↔ 第 n+1 条） | ✅ |
| 第 8 幕交互（2×n 铺砖三选一） | X 应用记录 | ⏳ 另立教程 PR |

---

## S11. 夹具与测试 [实现]

`fixtures/emir/fibonacci-two-books/` 是本契约的**示例与测试夹具**：`materials/` 两份虚构教材原文、`objects.json` 6 个 change set、`tutorial-projection.json`（只读教程投影：Desktop 测试 `emir_fixture_accepts_and_learning_view_marks_seen_material` 把 `objects.json` 走一遍真实的暂存 → 接受 → 地图投影后写出；平时逐字比对，过期时用 `MATHSCAPE_UPDATE_TUTORIAL_PROJECTION=1` 重跑该测试）。`build_objects.py` 生成 `objects.json`，`verify_fixtures.py` 做离线核对。

接入的测试：MCP `emir_fixture_change_sets_all_stage_in_order`（6 个 change set 依次全部 staged，地图不变）；Desktop `emir_fixture_accepts_and_learning_view_marks_seen_material`（一次接受、状态与可信度不变、学习视图标签）；vitest `tutorial-projection.spec.ts`（投影里每条对齐线的白话标签与前端模板一致、不出现禁用词）。

| 夹具内容 | 覆盖的契约条款 |
|---|---|
| 6 个 change set、53 项（13 span、13 来源单元、6 书内关系、2 约定卡、6 共享对象、9 对齐线、4 地图 Debt） | S2 全部 payload；S8 一个目标 |
| `a.yi.def`（overlaps_with + lost_information + term_index_map） | S2.4、S9.1 部分重合标签 |
| `a.yi.thm` / `a.yi.lem`（specializes + statement_parameter 映射 + see_also） | S2.4、S1 措辞约束 |
| `a.yi.ex`（problem_parameter 映射 k = n+1） | S2.3、S2.4 |
| `d.yi.f_eq_F` 被三个后续 change set 的 `required_assumptions` 引用 | S2.5 消费者反查；S4.5 跨 change set 依赖 |
| `d.puzzle.all_k` 挂在共享对象上 | S2.5、S10 |
| `ds.yi`（`sequence_index_origin = 1`、`terminology` 为 inferred） | S2.6、S5.2 `inferred_convention` |
| `e.fib_def` / `e.cassini` / `e.qpow` 的 conventions 与 mathlib_baseline（全部 `unchecked`；`confirmed` / `not_found` 只由核对入口写） | S2.2、决定 a |
| `revision_history`：两次 v1 → v2 | S6 |

`verify_fixtures.py`（夹具目录内），覆盖数学核对和 S5.1 中能离线判断的项：引用闭合与种类、id 推算、unused_span、依赖无环、禁止状态、`same_as`、一个目标、白话标签禁用词、index_shift。实现 PR 的单元测试建议直接以 `objects.json` 为输入：编译 → 校验全部 `staged`；再逐项构造反例（改一个字段触发一个失败码），每个 S5.1 码至少一例。

---

## S12. 勘误（本 PR 已在 P2 中一并修正）

| 位置 | 原文 | 应为 | 依据 |
|---|---|---|---|
| P2 §4.2.1 示例，`source_unit` 的 payload | `"unit_kind": "theorem"` | `"kind": "statement"` | `crates/mathscape-domain/src/map_edit.rs` `SourceUnitDraft.kind: DiscoveryUnitKind`；`discovery_proposal.rs` 的 `DiscoveryUnitKind` 没有 `theorem`，定理和命题用 `statement`；P2 §4.2.3 正文已说明字段名是 `kind`（2026-11-10），但示例未同步 |
| P2 §4.2.3 表 | “任意 `retire` ❌” | “来源层 `retire` ❌”，语义层见 S4.4 | 用户 2026-11-13 决定（S13.1 第 1 条） |
| P2 §4.2.3 表 | “来源层 `retire` ❌” | “`source_relation` / `retire` ✅；`source_unit`、`source_span` 的 `retire` ❌” | 用户 2026-11-23 决定（S4.4） |

---

## S13. 决定记录与仍待决事项

### S13.1 用户 2026-11-13 的决定（已在本 PR 实现）

| # | 事项 | 决定 |
|---|---|---|
| 1 | retire | 选项 B：语义层允许 Agent 提议 retire（S4.4）；Debt `paid` / `waived` 只能用户设，Agent 最多 `claimed_paid`。2026-11-23 用户追加：来源层的书内关系也可提议 retire，来源单元和原文证据不变 |
| 2 | Debt 还清的确认权 | `claimed_paid → paid` 只能用户确认；还清证据第一期只能引用对象 |
| 3 | 两套对齐状态 | 采纳固定映射；`TrustRecord.alignment` 不可直接写 |
| 4 | statement 回链 span | 是措辞来源证据，不是归属 |
| 5 | lost_information | 内嵌在对齐线里 |
| 7 | 学习视图 | 「别的材料里见过」自动计算；「新的」「新约定」+ 未还清账目汇总；用户研读进度另存本地 sidecar，不替代对齐推导标签 |
| 8 | mathlib 基线 | unchecked / confirmed / not_found 三态，confirmed 只由服务端查到后写入并记 mathlib 版本；无 profile 保持 unchecked；提供重新核对入口 |
| 9 | 一个目标的粒度 | 每个 change set 一个 `target_object`；`cs.fib` 带 theory + concept + definition 可以接受 |
| 10 | “限制”关系 | 不新增，继续用 `overlaps_with` |
| 11 | `formally_related` | 本期不开放 |
| 12 | id 前缀 | 采纳 `semantic-entity` / `alignment` / `debt` / `dialect-scope`；测试里的 `mathscape:semantic/` 改为 `mathscape:semantic-entity/` |
| 13 | 教程投影 | 只读、内存中的教程投影（由夹具生成的 JSON），不写用户工作区 |

### S13.2 本机 mathlib 名称核对（2026-11-13，用户 Mac，profile `lean4-4.33.1-mathlib-4.33.1`，只读 `rg`）

| 夹具对象 | 名称 | 结果 |
|---|---|---|
| `e.fib_def` | `Nat.fib` | 存在：`Mathlib/Data/Nat/Fib/Basic.lean:59`（`namespace Nat`，`fib_zero : fib 0 = 0`） |
| `e.cassini` | `Int.fib_succ_mul_fib_pred_sub_fib_sq` | 存在：`Mathlib/Data/Int/Fib/Lemmas.lean:28`，`(n : ℤ)`，右边是 `(-1) ^ n.natAbs` |
| `e.qpow` | Fibonacci 矩阵幂引理 | 这份 mathlib 中没有找到（搜索 `!![1, 1; 1, 0]` 与含 `fib` 的矩阵命题均无结果），夹具中 `decl = null` |

这只是开发时的人工核对；夹具里仍写 `unchecked`，由核对入口在用户机器上写 `confirmed` / `not_found`。

### S13.3 仍待决

用户研读进度的归属已落实为独立 `study_marks` sidecar，不属于地图对象（S9.1）。

1. **约定卡与来源单元的绑定**：第一期用 `anchor_subtree` 派生，不写 `SourceSemanticUnit.dialect_binding`；什么时候回写？
2. **`formally_related` 开放的时间**（与 Lean 工具契约联动）。

---

## S14. 阶段二扩展：S2 完整（多分支 / 守卫 / 排除）与 S3 前半（局部符号表 / 表示核 R / 表示绑定） [2026-11-25 实现]

本节在不改变阶段一既有对象二进制/JSON 向后兼容性的前提下，补齐 S2 完整内聚结构与 S3 前半表示层对象。SQLite 表结构保持 `schema v27` 不变（复用 `EntityKind::RepresentationCore` 与 `EntityKind::RepresentationBinding`），MCP 工具协议升至 `mathscape-mcp/21`。

### S14.1 S2 内聚多分支、守卫与排除边界（`SemanticEntity` 扩展）

不在主地图画布上拆出细碎的守卫或分支节点；`declaration` 与 `problem_schema` 通过可选数组内聚表达分段承诺（缺省均为空，旧单分支对象无需改动）：

```jsonc
{
  "declaration": {
    "declaration_kind": "theorem",
    "concept": "<concept id> | null",
    "binders": [ { "name": "N", "type": "ℕ", "role": "universal" }, { "name": "x", "type": "ℝ", "role": "universal" } ],
    "assumptions": [ { "text": "$N \\ge 1$" } ],
    "statement": { "text": "有限几何和 $S_N(x) = \\sum_{k=0}^{N-1} x^k$ 在 $x \\neq 1$ 与 $x = 1$ 下分段给出。" }, // branches 非空时可省略
    "guards": [
      { "guard_id": "regular_x_ne_1", "label": "常规情形",
        "predicate": { "text": "$x \\neq 1$", "evidence_spans": ["<span id>"] } },
      { "guard_id": "degenerate_x_eq_1", "label": "退化边界",
        "predicate": { "text": "$x = 1$" } }
    ],
    "guard_partition": {
      "status": "partition | disjoint_partial | overlapping | unspecified",
      "note": "实数域上 x ≠ 1 与 x = 1 互斥且完备"
    },
    "branches": [
      { "branch_id": "fraction_form", "label": "分式闭合式",
        "guards": ["regular_x_ne_1"], "is_degenerate": false,
        "binders": [], "assumptions": [],
        "conclusion": { "text": "$\\sum_{k=0}^{N-1} x^k = \\frac{1 - x^N}{1 - x}$" },
        "evidence_spans": ["<span id>"] },
      { "branch_id": "constant_sum", "label": "常数退化值",
        "guards": ["degenerate_x_eq_1"], "is_degenerate": true,
        "conclusion": { "text": "$\\sum_{k=0}^{N-1} 1^k = N$" } }
    ],
    "exclusions": [
      { "case": { "text": "在 $x = 1$ 处直接代入分式 $\\frac{1 - x^N}{1 - x}$" },
        "kind": "undefined | diverges | out_of_scope | counterexample",
        "reason": "分母 1 - x 为零，分式本身无定义，须改走退化分支 constant_sum",
        "evidence_spans": ["<span id>"] }
    ],
    "uses_entities": []
  }
}
```

- `problem_schema` 具有同构的 `guards`、`guard_partition`、`branches`（字段为 `constraints` + 必填 `task`）与 `exclusions`。
- **主干式兼容**：非 `definition` 的 `declaration` 当 `branches` 非空时，顶层 `statement` 允许省略；`problem_schema` 当 `branches` 非空时，顶层 `task` 允许省略。
- **身份 vs 可改**：`guards`、`guard_partition`、`branches` 属于数学承诺身份（不可在 `edit` 中篡改）；`exclusions` 可在 `SemanticEntityChanges` 中增补。
- **分支对齐（`Alignment.target_branches`）**：
  - `Alignment` 新增可选 `target_branches: ["<branch_id>", ...]`（支持 `edit` 修改）。
  - 阻塞校验：`target_branches` 非空时，`target` 必须含 `branches` 且每个 `branch_id` 均存在、不重复（否则 `invalid_branch_ref`）。
  - 审核提醒：当 `target` 含 `>= 2` 个分支，且对齐关系为 `expresses | logically_equivalent | exact_realization`，同时 `target_branches` 与 `lost_information` 均为空时，产出 `warn: branch_coverage_unspecified`。

### S14.2 `DialectScope.local_symbols`（局部符号表）

在 `DialectScope` 内新增可选 `local_symbols` 数组（`conventions` 仍至少 1 条，`local_symbols` 可通过 `EditDialectScope` 更新）：

```jsonc
{
  "local_symbols": [
    { "symbol": "A(x)", "role": "sequence | series | polynomial | function | operator | variable | index | constant",
      "meaning": "数列 (a_n)_{n≥0} 的普通母函数",
      "domain": { "text": "$R[[x]]$" },
      "evidence_spans": ["<span id>"] }
  ]
}
```

- 同一 `DialectScope` 内 `symbol` 非空且不得重复（重复报 `duplicate_local_symbol`）。

### S14.3 `RepresentationCore`（表示核 R）

- `kind = "representation_core"`，稳定 id 前缀：`mathscape:representation-core/<64-hex>`（`EntityKind::RepresentationCore`）。
- 用于表达跨教材共享的数学表示透镜（如数列表示 `ℕ → R`、形式幂级数表示 `R[[X]]`），是后续跨表示运输 `T` 的标准端点。

```jsonc
{
  "home_theory": "<theory id>",
  "preferred_labels": [
    { "lang": "zh", "label": "形式幂级数表示核" },
    { "lang": "en", "label": "Formal power series representation" }
  ],
  "aliases": ["FPS representation", "R[[X]] 表示"],
  "plain_label": "形式幂级数表示 R[[X]]",
  "carrier": { "text": "交换环 $R$ 上的形式幂级数环 $R[[X]]$", "note": "Lean: PowerSeries R" },
  "represented_object": "<concept/declaration id> | null",
  "binders": [ { "name": "R", "type": "CommRing", "role": "parameter" } ],
  "operations": [
    { "name": "coeff",
      "signature": { "text": "$[X^n] F(X)$：提取第 $n$ 次项系数", "note": "PowerSeries.coeff R n" },
      "note": "把形式幂级数还原到第 n 项系数" }
  ],
  "invariants_and_domain": [
    { "text": "两个形式幂级数相等当且仅当对一切 $n \\in \\mathbb{N}$ 第 $n$ 次项系数相等，不要求实/复变数收敛。" }
  ],
  "conventions": [],
  "mathlib_baseline": { "decl": "PowerSeries", "status": "unchecked", "note": "Mathlib.RingTheory.PowerSeries.Basic" },
  "uses_entities": [],
  "description": "把无穷数列编码为形式未定元 X 的幂级数以使用代数乘法与逆元。"
}
```

- **检索与地图投影**：`workspace.search` 新增 `kinds: ["representation_core"]`（组名「表示核」）；主地图投影为 `GlobalSemantic` 层「表示核」六边形节点，并合成 `in_theory`、`of_concept`（若写了 `represented_object`）与 `uses_entity` 边。
- **退役保护**：仍有活动 `RepresentationBinding` 指向该 `RepresentationCore` 时不得单独退役；仍有活动 `RepresentationCore` 归属某 `theory` 时不得退役该 `theory`。

### S14.4 `RepresentationBinding`（表示绑定边）

- `kind = "representation_binding"`，稳定 id 前缀：`mathscape:representation-binding/<64-hex>`（`EntityKind::RepresentationBinding`）。
- 连接一张 `DialectScope` 与一个 `RepresentationCore`（地图关系 `binds_representation`：`约定卡 ──绑定为──► 表示核`）。单张 `DialectScope` 可同时绑定多个 `RepresentationCore`（如同时绑定数列表示核与形式幂级数表示核）。

```jsonc
{
  "dialect_scope": "<dialect-scope id>",
  "representation": "<representation-core id>",
  "symbol_map": [
    { "local_symbol": "g(t)",
      "target_expr": { "text": "$F(X) = \\sum_{m \\ge 1} b_m X^m \\in \\mathbb{R}[[X]]$（常数项 $F_0 = 0$）" },
      "role": "series",
      "note": "把实变数 t 提升为形式未定元 X，首项从 1 起算故第 0 次项置 0" }
  ],
  "index_and_domain_adaptations": [
    { "text": "灯塔从 $m = 1$ 起算，映射到共享形式幂级数时约定 $[X^0] F(X) = 0$，对 $m \\ge 1$ 有 $[X^m] F(X) = b_m$。" }
  ],
  "lost_information": [
    { "short": "原书要求 (-r, r) 内绝对收敛",
      "claim": "灯塔将 g(t) 定义为收敛区间 (-r, r) 上的实解析函数，而形式幂级数表示核不携带收敛半径信息",
      "direction": "source_has_target_lacks" }
  ],
  "evidence_spans": ["<span id>"],
  "status": "retrieved_candidate | context_checked | partially_aligned | ambiguous | disputed | incompatible",
  "map_label": "绑定为形式幂级数（含收敛域剥离）",
  "plain_note": "把实收敛幂级数当作形式幂级数使用时，代值求值需另挂收敛性账目。"
}
```

- **身份 vs 可改**：`dialect_scope` 与 `representation` 为身份字段（不可 `edit`）；其余字段支持 `EditRepresentationBinding`。已接受对象支持用户专用 `SetRepresentationBindingReview`（与 `SetAlignmentReview` 对称）。
- **挂账扩展**：`Debt.attached_to` 与 `Debt.paid_by[].ref` 支持指向 `RepresentationCore` 与 `RepresentationBinding`；当目标退役时挂接的未结 `Debt` 自动转 `obsolete`。
- **双书黄金夹具**：`fixtures/emir/generating-functions-two-books/` 完整覆盖 S14.1–S14.4 全部结构与端到端测试。

---

## S15. E1 扩展：`SemanticKind` 新增三类共享子类（`mathematical_object` / `proof` / `method_pattern`） [2026-12-17 实现]

依据 [emir-proposal-coverage-v0.1.md](proposals/emir-proposal-coverage-v0.1.md) §0 与 §3.2（2026-12-17 负责人拍板），在不改动既有 4 类 `semantic_kind` 序列化形状与 SQLite `map_objects` 表结构的前提下，新增 3 个 `SemanticKind`；MCP 工具协议升至 `mathscape-mcp/30`，`mathscape-worknet` Skill 升至 `0.10.6`。

- **`mathematical_object`（数学对象）**：具体可跨来源复用的数学个体（区别于概念族 `concept` 与精确说法 `declaration`）。主体字段：`canonical_type`（必填 `StructuredText`）、可选 `concept`（指向 `concept`）、`parameters`、`defining_declaration`（指向 `declaration`）、`defining_properties`（与 `defining_declaration` 至少填其一）、`exclusions`、`uses_entities`。`edit` 仅允许改顶层白名单及 `uses_entities` / `exclusions`。
- **`proof`（共享证明）**：可跨来源复用的证明路线（**不得**用原书 `source_unit(kind="proof")` 直接充当 `target_declaration`）。主体字段：`target_declaration`（必填，指向共享 `declaration`）、`proof_strategy_kind`（`direct | induction | contradiction | case_split | generating_function | transport | constructive | other`）、`required_assumptions`、`outline_steps`（必填非空，含唯一 `step_id`、`summary`、可选 `label`/`evidence_spans`）、`uses_entities`、`method_patterns_used`（指向 `method_pattern`）。E2 的证明状态引用字段（`root_state` / `transition_refs` 等）暂不开放（`deny_unknown_fields` 拒绝）；服务端在 `SemanticEntity` 顶层派生只读 `structural_completeness: "outline_only"`，禁止 Agent 提交（`forbidden_server_field`）。`edit` 额外允许改 `outline_steps` 与 `method_patterns_used`。
- **`method_pattern`（方法模式）**：跨实例提炼的可复用方法模式。主体字段：`parameters`、`applicability_guards`（必填非空 `GuardSpec[]`，缺报 `missing_applicability_guard`）、`input_contract`（必填）、`output_contract`（必填）、`skeleton_steps`（`OutlineStep[]`）、`instance_refs`（必填非空且不重复，指向共享 `proof` 或来源层 `proof | solution | method` 单元）、`trigger_cues`（可选 `StructuredText[]`，钩子 `E-H2`，仅作条件化检索线索并索引入 `workspace.search` 别名，**不替代** `applicability_guards`）、`uses_representations`（指向 `RepresentationCore`）、`exclusions`、`uses_entities`。E4 的 `macro_refs` 暂不开放。服务端在 `SemanticEntity` 顶层按去重后的独立实例数（指向同一 `target_declaration` 的多条证明或指向同一目标单元的多条 `proves`/`solves` 单元仅计 1 个独立实例）派生只读 `promotion_status`：`candidate_single_instance`（`< 2`，并产出 `warn: single_instance_method_pattern`）或 `promoted_multi_instance`（`>= 2`），禁止 Agent 提交（`forbidden_server_field`）。`edit` 额外允许改 `skeleton_steps`、`instance_refs`、`trigger_cues`、`uses_representations`。
- **检索与图投影**：`workspace.search` 新增可选 `semantic_kind` 过滤参数；`graph.neighborhood` 与图投影新增 5 种 `SemanticBridge` 合成边：`defined_by`、`proves_declaration`、`uses_method`、`instantiated_by`、`uses_representation`（`mathematical_object.concept` 复用 `of_concept`，三者 `uses_entities` 复用 `uses_entity`）。
- **规划器硬化**：`MapEditPayload::try_entity_kind()` 显式拒绝未知 `payload_kind`，不再静默降级为 `SourceSemanticUnit`。

---

## S16. E2 扩展：证明局部四元组（`proof_context` / `proof_state` / `proof_transition` / `expression_candidate`） [2026-12-17 实现]

依据 [emir-proposal-coverage-v0.1.md](proposals/emir-proposal-coverage-v0.1.md) §0（`E-D2`）、§0.1（`E-H3`）、§3.3 与 §5，在不新增 SQLite 迁移的前提下开放 4 类证明局部 `EntityKind`（均采用 `PayloadShape::Entity`）；MCP 工具协议升至 `mathscape-mcp/31`，`mathscape-worknet` Skill 升至 `0.10.7`。

- **`proof_context`（证明上下文，前缀 `mathscape:proof-context/<64-hex>`）**：不可变差量节点，**仅支持 `create` 与 `retire`**（`edit` 报 `operation_not_supported`）。字段：`parent_context`（可选，判环 `context_cycle`）、`dialect_scope`（必填 `DialectScope`）、`representation_binding`（可选）、`branch_label`、`introduced_locals`（`Binder[]`，同上下文 `name` 唯一）、`introduced_assumptions`（内嵌 `LocalAssumption[]`：唯一 `assumption_id`、必填 `surface_statement`、可选 `expression` 指向祖先上下文内 `ExpressionCandidate`、`explicitness` 默认 `explicit`、可选 `evidence_refs`）、`discharged_assumptions`（`LocalAssumptionRef[]`，必须位于父上下文有效假设链内，否则 `assumption_out_of_scope`）、`plain_note`。服务端按规范化 `(parent_context, dialect_scope, representation_binding, introduced_locals, introduced_assumptions, discharged_assumptions)` 计算只读 `effective_context_hash`（忽略 `branch_label`/`plain_note`；禁止 Agent 提交，`forbidden_server_field`）；与其他活动上下文哈希一致时产出非阻塞 `warn: duplicate_proof_context`，含 `inferred`/`conventional` 假设时产出 `info: inferred_assumption`。读接口（`graph.get` 与 `semantic_object_detail`）附加服务端物化的 `effective_assumptions`（沿父链展开并剔除已释放项，不持久化）。
- **`proof_state`（证明状态，前缀 `mathscape:proof-state/<64-hex>`）**：不可变快照端点，**仅支持 `create` 与 `retire`**（`edit` 报 `operation_not_supported`）。字段：`context`（必填 `ProofContext`）、`state_kind`（`open | closed`）、`goals`（`ExpressionCandidate[]`；`open` 必填非空否则 `empty_open_goals`，`closed` 必须为空；每项的 `proof_context` 若非空必须位于 `context` 祖先链内，否则 `expression_out_of_scope`）、`representation_binding`、`source_unit`、`label`、`plain_note`。即使 `state_kind = "closed"`，服务端仍写入 `trust.proof = none`。
- **`proof_transition`（证明过渡，前缀 `mathscape:proof-transition/<64-hex>`）**：D/T/X 发现前的中性步骤记录，支持多输入/多输出。`transition_kind`（`rewrite | case_split | apply | introduce | transport_step | close | other`）、`input_states`（非空 `ProofState[]`，空报 `empty_input_states`）、`output_states`（非 `close` 时非空，空报 `empty_output_states`）为身份字段不可 `edit`；可 `edit` 字段：`operator_label`（非空）、`used_assumptions`、`instantiations`（可选 `[{ binder, value_expr, note }]`，钩子 `E-H3`）、`used_entities`、`discharges_assumptions`、`source_unit`、`evidence_refs`（指向 `Evidence`，E3 开放创建）、`plain_note`。`used_assumptions` 与 `discharges_assumptions` 中每一项 `{ proof_context, assumption_id }` 必须同时位于**所有**输入状态上下文的有效假设链内且未被释放，否则阻断为 `assumption_out_of_scope`（防止兄弟分支假设外泄）。缺形式证书不阻断（`trust.proof = none`）；若输出状态可经活动过渡回到输入状态，产出非阻塞 `warn: proof_transition_cycle`。
- **`expression_candidate`（表达式候选，前缀 `mathscape:expression-candidate/<64-hex>`）**：带出处的表达式。`dialect_scope`（必填）、`proof_context`（可选）、`surface_latex`（必填非空）为身份字段不可 `edit`；可 `edit` 字段：`candidate_status`（Agent 仅可写 `parsed | disambiguated | rejected`；**`typechecked` 报 `forbidden_candidate_status`**）、`parsed_ast_artifact`、`source_spans`、`symbol_refs`、`plain_note`。服务端只读字段 `typed_ast_artifact` / `typecheck_evidence` 禁止 Agent 提交（`forbidden_server_field`）。
- **既有对象联动**：
  - `SemanticEntity(proof)` 开放可选 `root_state`（身份字段，不可 `edit`）、可 `edit` `transition_refs` 与 `terminal_state_refs`；`outline_steps` 与 `transition_refs` 至少填其一。服务端 `structural_completeness` 派生为 `outline_only`（无 `transition_refs`）、`transition_partial`（有过渡但未全闭环或含环）或 `transition_closed`（无环且全部叶/终止状态为 `closed` 或由空输出 `close` 闭合，**仍不提升 `trust.proof`**）。`formal_evidence_refs` 仍留 E3。
  - `Debt.attached_to` 扩展支持 `ProofContext`、`ProofState`、`ProofTransition`、`ExpressionCandidate`；目标退役时挂接账目自动级联为 `obsolete`。
- **读回与默认折叠（`E-D2`）**：主地图画布预设（`overview` / `source` / `material`）及 MCP `graph.neighborhood` 的 `heuristic` / `structural` / `semantic_only` 预设默认折叠 4 类证明局部节点与 11 种 `proof_local` 合成边（`has_proof_root`、`has_proof_step`、`has_terminal_state`、`child_of_context`、`in_dialect_scope`、`in_context`、`has_goal`、`from_state`、`to_state`、`located_at`、`uses_expression`）。可通过 `graph.get`、`graph.neighborhood(preset="proof_local")`（展开证明局部节点与 `debt_on`，在共享声明/约定卡处收敛为 sink）或显式 `edge_types`（`preset="raw"`）完整读回。

---

## S17. E3 扩展：局部符号/引用、`evidence`、`operational_profile`、`theory_adapter` 与对齐/绑定增强 [2026-12-18 实现]

依据 [emir-proposal-coverage-v0.1.md](proposals/emir-proposal-coverage-v0.1.md) §0（`E-D3`）、§0.1（`E-H1` / `E-H3`）、§3.1.1 与 §3.4，在不新增 SQLite 迁移的前提下开放 3 类顶层 `EntityKind`（`evidence`、`operational_profile`、`theory_adapter`，均走 `PayloadShape::Entity`）并补齐 `LocalSymbol` / `LocalReference` 的可定位内嵌键；MCP 工具协议升至 `mathscape-mcp/32`，`mathscape-worknet` Skill 升至 `0.10.8`。

- **`LocalSymbol` 与 `DialectScope.parent_scope`（E3.1）**：`DialectScope.parent_scope` 正式开放，沿父链判环（`scope_cycle`）；`LocalSymbolRole` 补齐 `overloaded | notation | binder`；`local_symbols[]` 新增可选域内唯一 `symbol_id`（寻址 `<scope_id>#sym/<sid>`；省略时服务端按规范化符号确定性派生，重复报 `duplicate_local_symbol_id`；允许 `role = overloaded` 在不同 `symbol_id` 下复用同符号名）、`introduced_at`（`SourceSpan`）与 `local_type_candidates`（`ExpressionCandidate[]`）。删除或缺失仍被活动 `Alignment`、`RepresentationBinding.symbol_map`、`TheoryAdapter.symbol_map` 或 `ExpressionCandidate.symbol_refs` 引用的 `symbol_id` 时阻断 `referenced_local_symbol`。
- **`LocalReference`（E3.1a）**：`SourceUnitDraft` 与 `SourceUnitChanges` 暴露可选 `local_references[]`（含唯一 `ref_id`，寻址 `<unit_id>#ref/<ref_id>`，重复报 `duplicate_local_reference_id`）。`resolved` 须恰好 1 个目标、`unresolved` 须 0 个目标（否则 `inconsistent_local_reference`）；`source_span` 须归属同一 `SourceArtifact`（否则 `cross_source_reference`）。未解析/候选/歧义/损坏引用**绝不**投影为 `cites` 边。
- **`evidence`（证据，前缀 `mathscape:evidence/<64-hex>`，E3.2）**：签发权分离——`parser_output` / `human_review` 禁建（`forbidden_evidence_kind`）；`source_quote` 须带 `source_spans`；`computation` 须绑定本地 `sage_receipt`（否则 `missing_verified_receipt`，禁以 `scene`/`sketch` 冒充）；`typecheck` / `kernel_certificate` 须绑定本地且通过完整性与 `check_status == checked` 校验的 `lean_receipt`；`counterexample` 须带 `refutation_scope` 与非空 `witness_summary`（`assignment` + `expected_if_valid` + `actual`），支持可选 **`E-H1` `broken_guards`**（必须位于 `supports` 活动对象的守卫集合内且不重复，否则 `invalid_guard_ref`）；`llm_analysis` 须填 `summary`。`propose_changes` 针对 `SageReceiptStore` / `LeanProfileStore`+`LeanReceiptStore` / `MathSceneStore` / `MathSketchStore` 核验 `receipt_refs` 存在性与状态（失败报 `invalid_receipt_ref`；浮点 Sage 回执产出 `info: numeric_float_receipt`）。服务端写入只读 `verification_tag`（禁止 Agent 提交，`forbidden_server_field`），且**不抬升 `trust.proof` / `trust.typing`**。手工无回执反例与 `llm_analysis` 分别产出 `info: unverified_witness` / `info: non_proof_evidence`。仅 `summary`、`supports`、`caveats` 支持 `edit`。
- **`operational_profile`（运行特性，前缀 `mathscape:operational-profile/<64-hex>`，E3.3）**：将 `granularity`（`L0 | L1 | L2 | custom`）与 `audience_kind` / `preferred_operators` / `cost_notes` / `task_context` / `description` 从 `RepresentationCore` 解耦。`representation_core` 与 `granularity` 不可 `edit`；非法枚举值报 `invalid_enum_value`。`RepresentationCore` 同步增可选 `default_profile`（须属于同一表示核）。
- **`theory_adapter`（理论适配器，前缀 `mathscape:theory-adapter/<64-hex>`，E3.4）**：跨 `DialectScope` / `SemanticEntity(theory)` → `SemanticEntity(theory)` 的可复用翻译契约。`source`、`target_theory`、`directionality`（`one_way | partial_bidirectional | bidirectional`）不可 `edit`。`symbol_map` 与 `assumption_map` 至少填其一；**防无条件反转**：`directionality = bidirectional` 且 `lost_information` 非空而 `inverse_guards` 为空时阻断 `contradictory_bidirectionality`。`evidence_refs` 接受 `Evidence | SourceSpan`。
- **既有对象与读侧联动（E3.5）**：
  - `Alignment.source` 扩展为字符串（`SourceSemanticUnit` / `ExpressionCandidate` / `SemanticEntity`）或 `LocalSymbolRef`（`{ dialect_scope, symbol_id }`）；`SourceContext` 增 `Theory { home_theory }`；新增可选 `theory_adapter`、**`E-H1` `target_guards`**（校验存在且不重复，`invalid_guard_ref`）与 `evidence_refs`（`evidence_spans` 与 `evidence_refs` 至少其一非空）。
  - `RepresentationBinding` 新增可选 **`E-H3` `symbol_map[].symbol_id`**、`theory_adapter`、`operational_profile`（须属于同一 `representation`）与 `evidence_refs`（`evidence_spans` 与 `evidence_refs` 至少其一非空）。
  - `ExclusionSpec` 增可选 `evidence_refs`；`ProofBody` 开放可选 `formal_evidence_refs`（可 `edit`）；`Debt.attached_to` 扩展支持 `Evidence`、`TheoryAdapter`、`OperationalProfile`。
  - 图投影与 `graph.neighborhood` 新增 7 种边（`child_of_scope`、`evidences`、`supported_by`、`backed_by_span`、`profile_of`、`adapts_from`、`adapts_to`）与 3 类节点（`evidence`、`operational_profile`、`theory_adapter`）；`aligns` 边在源端为 `LocalSymbolRef` 时附加 `source_symbol_id`。`proof_step` 与 `states`/`poses` 本批次按最小兼容原则暂不放开。

---

## S18. E4 扩展：推理 `D`、运输 `T`、宏 `X` 与条件/失败见证 [2026-12-18 实现]

依据 [emir-proposal-coverage-v0.1.md](proposals/emir-proposal-coverage-v0.1.md) §0（`E-D1` 方案 A / `E-D4`）、§0.1（`E-H2`）、§3.5、§3.6 与 §4–§5，在不新增 SQLite 迁移的前提下开放最后 3 类顶层 `EntityKind`（`inference`、`transport`、`macro`，均走 `PayloadShape::Entity`），并对 12 类系统签发对象返回 `forbidden_system_kind`；MCP 工具协议升至 `mathscape-mcp/33`，`mathscape-worknet` Skill 升至 `0.10.15`。

- **`inference`（`D`，前缀 `mathscape:inference/<64-hex>`，E4.1）**：固定表示内的 AND 推理超边（指向同一 `conclusion` 的多条 `inference` 构成 OR）。`representation`（`RepresentationCore`）、`conclusion`（`ProofState`）、`premises`（`ProofState[]`，允许空数组）、`aggregation`（固定 `"AND"`）为身份字段不可 `edit`；`level`（`tactic_level | kernel_level | macro_level`）、`operator_label`、`macro_ref`（`level = macro_level` 必填）、`witness_transition`、`expands_to`（`Inference[]`）、`evidence_refs`、`plain_note` 支持 `edit`。阻断规则：`conclusion` 出现在 `premises` 中报 `self_cyclic_inference`；若 `conclusion` 或任一 `premise`（或其所属 `ProofContext`）的 `representation_binding` 与 `inference.representation` 不一致报 `cross_representation_inference`；`expands_to` 成环报 `inference_expansion_cycle`。服务端派生只读 `certification_status`（`candidate | certified`，仅当 `evidence_refs` 含有效 `kernel_certificate` 且 `verification_tag == lean_kernel_receipt` 时为 `certified`，禁止 Agent 写入，**仍不抬升 `trust.proof`**）。`graph.get` 附加 `direction_semantics`（`certificate_direction: premises_to_goal`，`search_direction: goal_to_premises`）。
- **`transport`（`T`，前缀 `mathscape:transport/<64-hex>`，E4.2 / `E-D1` 方案 A）**：两个不同 `RepresentationCore`（$R \to R'$）之间的跨表示运输与重建契约。`source_representation`、`target_representation`、`transport_tier`（`goal_reduction | embedding | equivalence | theory_morphism | heuristic_analogy`）不可 `edit`；`label`、`forward_map`、`reverse_map`、`source_schema`、`target_schema`、`preconditions`（`GuardSpec[]`，纳入 `E-H1` 守卫寻址集合）、`preserved_invariants`、`lost_information`、`exclusions`（含可选 `evidence_refs`）、`rebuild_evidence_refs`、`reverse_evidence_refs`、`witness_transitions`、`plain_note` 支持 `edit`。阻断规则：`source_representation == target_representation` 报 `same_representation_transport`；`transport_tier = equivalence` 缺 `reverse_map` 报 `missing_reverse_map`；`ProofTransition` 新增可选 `transport_ref`（`{ transport, direction: forward | reverse, reverse_transport? }`），对非 `equivalence` 运输执行 `direction = reverse` 若既无带非空 `reverse_evidence_refs` 的 `reverse_map` 也无端点严格相反的活动 `reverse_transport`，报 `unidirectional_transport_reversal`。服务端按 `rebuild_evidence_refs` 派生只读 `verification_status`（`unverified_candidate | computation_checked | verified`，无 `kernel_certificate` 绝不为 `verified`）。
- **`macro`（`X`，前缀 `mathscape:macro/<64-hex>`，E4.3）**：可展开复用宏；`ExtensionEvent` 作为**可追溯派生**（由对象修订元数据与 `graph.get` 的 `extension_event` 回溯，不另建实体）。`extension_kind`（`definitional | propositional | witness | interface | bridge | schema`）、`parameters`、`contract` 不可 `edit`；`label`、`declaration`、`method_pattern`、`expansion_refs`（`{ kind: proof_transition | inference | transport | evidence, id }[]`）、`trust_boundary_note`、**`E-H2` `trigger_cues`**（`StructuredText[]`）、`scope`（`local_proof | document | theory | library | global`）、`value_notes`（`compression_note` / `transfer_note` / `pedagogical_note`，与有效性分离）、`evidence_refs` 支持 `edit`。阻断规则：`expansion_refs` 为空且未同时提供非空 `trust_boundary_note` 与 `evidence_refs` 报 `unexpandable_macro`；沿 `Macro → expansion_refs(Inference) → expands_to* → macro_ref` 判环报 `macro_cycle`。服务端派生只读 `validity`（`open_debt | verified | unverified`），并在读时（`graph.get` 与 `semantic_object_detail`）反查活动 `Inference.macro_ref` 给出只读 `reuse_sites`。
- **既有对象增强、收紧与检索联动（E4.4 / §3.6）**：
  - `ProofBody` 开放可选 `inference_refs`（可 `edit`；`outline_steps`、`transition_refs`、`inference_refs` 至少填其一）；`MethodPatternBody` 开放可选 `macro_refs`（可 `edit`）。
  - `Evidence.supports` 扩展支持 `Inference`、`Transport`、`Macro`；`Debt.attached_to` 扩展支持 `Inference`、`Transport`、`Macro`、`SourceSemanticUnit`（目标退役自动级联 `obsolete`）；`Debt.FailureMode` 新增 `step | branch | transport`。
  - **表示核白名单收紧**：`RepresentationCore` 的 `carrier` 与 `binders` 移出 `edit` 白名单（`RepresentationCoreChanges` 与 `EDITABLE` 同步移除，修改报 `identity_field_edit`）。
  - **12 类系统签发对象显式拒绝**：`source_work`、`source_edition`、`source_artifact`、`ingestion_request`、`ingestion_result`、`conversion_run`、`document_index`、`region_candidate`、`map_build_unit`、`boundary_issue`、`parse_issue`、`quality_report` 经 `propose_changes` 写入统一报 `forbidden_system_kind`。
  - **图谱与检索**：新增 3 类节点（`transport`、`macro` 主画布与 `heuristic`/`semantic_only` 可见；`inference` 归入 `proof_local` 折叠层）与 13 种边（`has_premise`、`concludes`、`in_representation`、`expands_to`、`invokes_macro`、`witnessed_by`、`has_inference`、`transports_from`、`transports_to`、`uses_transport`、`implements_method`、`implemented_by_macro`、`defined_by_declaration`）；`workspace.search` 新增 `transport` 与 `macro`（含调查暂存叠加，并索引 `Macro.trigger_cues`）。

---

## S19. R4 扩展：用户直接修改暂存条目、所有权留痕、D18 警告与 `review_delta` [2026-12-20 实现]

依据 [inquiry-anchored-learning-map-v0.1.md](proposals/inquiry-anchored-learning-map-v0.1.md) §6.3（切片 5）与 §8（D18），在不新增 SQLite 迁移且保持 `mathscape-mcp/33` 兼容的前提下，开放用户在审核页直接修订暂存条目并形成完整的所有权与回传闭环（`mathscape-worknet` Skill 升至 `0.10.16`）：

- **用户直接修改暂存条目（`proposed_by = "user:amend"`）**：Desktop 命令 `preview_amend_change_set_item` / `amend_change_set_item` 复用 `propose_changes` 同一套编译、依赖与纯规划校验器，校验通过后以用户署名生成同一 `change_set_id` 的 `v + 1`，在 `result.amendment` 记录单次字段 diff（含理由），并在 `result.user_amendments[object_id]` 跨多次修订及 `system:split` 累积保留用户改动（校验失败时不替换当前 `staged` 版本）。
  - **白名单 vs 身份字段分流**：仅修改 S4.3 / 来源层编辑白名单字段时，下游未决依赖自动重指到 `v + 1` 并保持 `staged`；修改身份字段仅限尚未接受的 `create` 条目（`edit` 条目改身份字段与修改 `retire` 条目均被拒绝），且会把引用该对象 ID 的下游待审提案转为 `blocked`（`dependency_identity_amended`，传递下游 `dependency_blocked`），仅引用同提案其他未改对象的下游保持 `staged`。
- **四类决策所有权留痕**：接受/拒绝决定在 `change_set_decisions.receipt_json` 与 `result.decision` 中记录 `decision_mode` 与逐对象 `object_provenance`，区分 `accepted_as_proposed`（由你确认）、`accepted_with_amendment`（由你修改）、`batch_accepted`（批量接受，未逐项打开）与 `rejected`（拒绝，含理由）。地图对象详情（`SemanticObjectDetail.ownership` 与 `EditContext.ownership`）回读最新接受归属；接受与修改仍不提升 `Trust`。
- **D18 软警告（`warn: overrides_user_amendment`）**：Agent 经 `propose_changes` 提交提案时，若通过 `supersedes` 覆盖/移除暂存版本中用户改过的字段，或对已入图且带用户修订记录的对象发起触及用户修改字段的 `edit` / `retire`，服务端发出非阻塞软警告 `warn: overrides_user_amendment`（并按 D19 使该条目默认不勾选）。
- **结构化决定回传（`mathscape.review_delta`）**：Desktop 在会话 `state_dir` 按线程维护增量水位，下一轮非倾听对话自动在 `<mathscape_turn_context>` 注入 `mathscape.review_delta`，按时间先后分页列出自上一轮以来用户的逐项接受/拒绝（含理由）与直接修改前后差异（每轮上限 16 条决定 / 12 条待审修改，游标仅推进到本轮实际送达项，并在轮次成功完成后才落盘，确保启动/执行失败与超限分页均不丢记录）；新建对话线程（「新对话」或新建线程手稿提交）在建线时把基线对准当下最新已归档决定 `rowid`，跳过更早的陈年历史决定，但保留当前仍处于 `staged`/`blocked` 的用户修改以及此后新做的决定；切回已有旧线程则继续按各自水位补发。无新决定时不注入。Skill 规定用户修改具有权威性，Agent 推翻前必须先用 `user.ask` 征询。
