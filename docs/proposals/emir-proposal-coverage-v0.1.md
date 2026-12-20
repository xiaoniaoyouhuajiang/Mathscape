# EMIR 核心对象经 `propose_changes` 入图

**E · E0 裁决与 E1–E5 全链实跑验收已闭环（2026-12-20）**　[首发路线](../roadmap.md) · [任务](../backlog.md) · [现行语义写契约](../semantic-write-contract.md) · [数据模型](../data-model.md) · [审核与拆分决定](inquiry-anchored-learning-map-v0.1.md)

> **核对基线**：E0 裁决基于 `main@a26053e`（`mathscape-mcp/29`）；E1–E4（PR #125 / #127 / #129 / #133）与 R3/R4（PR #130 / #136 / #137）合入后，E5 在 `main@fe1eda9`（`mathscape-mcp/33`，SQLite migration `0035`，零新迁移）完成 32/32 `EntityKind` 全矩阵实跑核销（见 **§7**）。  
> **范围承诺**：首发要求 **EMIR 全部核心节点都能经 `propose_changes` 提议、审核、接受、重开与追溯**。E0 裁决 `E-D1 ~ E-D4` 与 3 个可选结构钩子（`E-H1 ~ E-H3`）已全部经 E1–E4 落地并通过 E5 实跑验收；§3–§5 保留为原始设计裁决与样例记录，现行生产写契约以 [semantic-write-contract.md](../semantic-write-contract.md) 为准。  
> **阅读提示**：核心拍板见 **§0** 与 **§4（`T` 独立 vs 派生对照）**；32 类实跑验收结论与代码证据直达 **§7**。

---

## 0. 负责人速览与待拍板清单

代码库 [EntityKind](../../crates/mathscape-domain/src/entity.rs) 共定义 **32** 类持久对象：

- **12 类**属于摄取/解析/诊断的**系统签发对象**（Agent 只可引用并报告缺失，禁止伪造）；
- **9 类**已通过 `propose_changes` 开放（3 类来源层 + 6 类语义层，其中仍有多处字段与端点受限，见 §2.2）；
- **11 类**仅有枚举预留、尚未开放写入（另加 `SemanticKind` 缺失的 3 个共享子类：`mathematical_object`、`proof`、`method_pattern`，以及 2 个非顶层子结构：`LocalAssumption`、`LocalReference`）。

不需要你逐行审完 32 类细节。真正影响**数学对象身份、用户决策权与首发范围**的只有下面 **4 个裁决点**（所有其余细节均已按推荐默认值对齐仓库既有约束，且留有可逆路径）：

| 编号 | 核心问题 | 推荐方案（已采纳） | 备选方案 | 状态 |
| --- | --- | --- | --- | --- |
| **E-D1** | **`Transport`（`T`，跨表示运输）** 是独立记录，还是从 `ProofTransition` 派生？（[路线图](../roadmap.md) 首要待决项，详见 §4） | **方案 A：独立条目 `transport`**（按实体存储、投影为跨表示边，绑定可选 `witness_transitions`）。支持跨题复用、单向反转拦截、单独挂账与局部拒绝（如保留形式推导、仅拒 `x=1` 代值）。 | **方案 B：仅由 `ProofTransition` 派生视图**。无需新增实体种类，但难以跨题引用、单独挂 `Debt` 或区分“偶发跳步”与“可复用运输契约”。 | `已采纳（2026-12-17）` |
| **E-D2** | **证明局部四元组**（`ProofContext` / `ProofState` / `ProofTransition` / `ExpressionCandidate`）的粒度与画布呈现 | **四者均设为独立条目**（`ProofContext`、`ProofState` 不可变，前者按有效上下文哈希驻留去重；`ProofTransition` 支持多输入/多输出；`ExpressionCandidate` 禁止 Agent 写 `typechecked`）。**主地图默认折叠进证明详情面板**，不平铺污染全局画布，但 `graph.get` / `graph.neighborhood` / 回执均可精确寻址。 | 把 `ExpressionCandidate` 合并进 `ProofState` 文本字段（省种类，但丧失 AST/类型检查回执与跨状态共享表达式身份）。 | `已采纳（2026-12-17）` |
| **E-D3** | **局部符号/假设/引用、证据、操作画像与适配器** 的独立身份边界 | `LocalSymbol`、`LocalAssumption`、`LocalReference` **作为可定位内嵌字段**（分别补稳定片段键 `<scope>#sym/<id>`、`<ctx>#asm/<id>`、`<unit>#ref/<id>`）；`Evidence`、`OperationalProfile`、`TheoryAdapter` **设为独立条目**。其中 `Evidence` 仅授权 Agent **桥接引用**，计算/内核回执内容仍由系统签发。 | 把 `LocalSymbol` 升格为顶层 `local_symbol` 独立条目（一符一 `StableId`，更贴合严格图查询，但显著增加提案条目数与旧夹具迁移成本）。 | `已采纳（2026-12-17）` |
| **E-D4** | **`Inference`（`D`）、`Macro`（`X`）的身份，与 `Alignment` / `Debt` / 失败见证边界** | `Inference`（AND 超边节点，显式区分搜索方向与证书方向）与 `Macro`（可展开招式，禁环，与 `method_pattern` 分工）**均设为独立条目**；`ExtensionEvent` 作为**可追溯派生**。不新增第 33 个枚举承载反例，复用 `Evidence(counterexample)`（带 `refutation_scope`）+ 扩展 `Debt.attached_to` + `ExclusionSpec`。 | `Inference` 与 `ProofTransition` 合并为同一类型（以字段区分中性步与 AND 推理），`Macro` 延迟到 `method_pattern` 稳定后再拆。 | `已采纳（2026-12-17）` |

### 0.1 为后续扩图 flow 预留的 3 个轻量可选结构钩子（`已采纳，2026-12-17`）

为保持 E 线领域模型的纯粹性，**挖空槽位、残缺草稿、投喂节奏、槽位闸门（`Slot Gatekeeper`）与跳过/留档交互全部留在 C（共建草稿）与 F（扩图 flow / 探索层 sidecar）**，绝不让未闭合半成品污染正式地图，也不在首发引入强制填槽、自动掌握分或 `V1–V4` 教学枚举。为使未来基于 `teach_exps` 观察（跨表征回程核对、破前提反例定位、条件化索引与单步代入诊断）的扩图 flow 能零返工对接 E 线，仅在以下位置预留 **3 个向后兼容的可选数学/检索字段**：

| 编号 | 挂载位置（归属批次） | 可选字段 | 语义边界（纯结构/检索，非教学脚本） | 状态 |
| --- | --- | --- | --- | --- |
| **E-H1** | `Evidence(counterexample)`、`Alignment`（E3） | `broken_guards` / `target_guards: ["<guard_id>", ...]` | 与现有 `Alignment.target_branches` 对称，允许把反例或对齐精确指到目标对象内的单条 `guard_id`（而非只指到整条 `Transport` / `Declaration`）；规划期校验存在且不重复 | `已实现·E5 已核销` |
| **E-H2** | `SemanticEntity(method_pattern)`（E1）、`Macro`（E4） | `trigger_cues: StructuredText[]` | 记录面向检索与识别的障碍/触发特征（如“需将离散和转成移位消项”“两函数值域区间求交”），仅作条件化检索线索，**不替代** `applicability_guards` 与 `input_contract` | `已实现·E5 已核销` |
| **E-H3** | `ProofTransition`（E2）、`RepresentationBinding.symbol_map[]`（E3） | `instantiations: [{ binder, value_expr, note }]`；`symbol_id: string` | 分别记录单步变量代入/实例化（`binder` → 表达式）与符号映射对 `DialectScope.local_symbols[].symbol_id` 的稳定键关联，便于精确寻址与局部 diff | `已实现·E5 已核销` |

> **与 C2 的提案层衔接备忘**：[participatory-subgraph-v0.1.md](participatory-subgraph-v0.1.md) §3 要求的“草稿修订 → 提案条目 → 已接受对象”对应关系，属于 **`propose_changes` 顶层元数据**（未来在 C2/R4 阶段新增与 `serves` 并列的可选 `origin_ref`），**不写入** EMIR 实体载荷。

> **决定记录（2026-12-17）**：负责人回复“全按推荐走；钩子记入提案；可以开始了”。下文中各条目的 `已裁决` 仅代表设计方向与默认边界已拍板，**不代表已实现或已通过 E5 验收**；个别标注“评估”的兼容细节（`source_unit` 的 `proof_step`、`source_relation` 的 `states/poses`、`RepresentationCore` 的 `carrier` 编辑白名单、`Debt.FailureMode` 扩展）在对应批次 PR 中按最小兼容原则拍板确认。

---

## 1. 如何判定覆盖

1. 调用者能给出合法的结构化提案，包含必要的引用、边端点、证据、适用域及归属。新增对象能被同一提案后续条目通过 `$new:<local_ref>` 引用。不得要求用户手工改库、手填保留字段或另走直接写图工具。
2. 暂存能读回，审核页展示数学内容、差异和依赖。接受、拒绝、部分拆分、修订和退役遵循各类对象的身份约束。允许“只创建/退役”的种类须有明确理由与反向测试。
3. 接受后重新打开能定位对象及来源，能从相邻对象找回关系。派生视图能回指生成它的提案条目与修订。若用户需单独引用、质疑、修订某项，必须说明其独立身份（`StableId` 或稳定内嵌片段键）如何保持。
4. 验收证据至少含实际请求、诊断、逐条决定、稳定 ID 与重开后的读回断言。枚举、截图、教程、`artifact.stage` 和 Agent 自述均不能单独证明覆盖。**用户的接受不代表证明通过或提升 `TrustRecord`**。

---

## 2. 当前写接口与明确无法表达的请求

### 2.1 已开放的 9 类提案条目（代码实核基线）

以 [MCP 分派](../../crates/mathscape-mcp/src/tools/propose.rs)、[语义分派与编辑白名单](../../crates/mathscape-mcp/src/tools/propose/semantic.rs)、[领域载荷](../../crates/mathscape-domain/src/semantic/mod.rs)、[发现提案枚举](../../crates/mathscape-domain/src/discovery_proposal.rs) 与 [语义规划器](../../crates/mathscape-orchestrator/src/semantic_plan.rs) 为准。下表纠正了初稿中两处与实际代码的细微偏差（`source_unit` 的 `proof_step` 与 `dialect_scope` 的 `parent_scope`）。

| 提案 `kind` | `create` | `edit` | `retire` | 对应 `EntityKind` | 实际能力与当前代码边界 |
| --- | --- | --- | --- | --- | --- |
| `source_span` | 是 | 否 | 否 | `SourceSpan` | 不可变原文证据（单 span 上限 4 KiB），服务端重读校验，跟随引用它的审核条目 |
| `source_unit` | 是 | 限字段 | 否 | `SourceSemanticUnit` | 仅接受 `DiscoveryUnitKind` **12** 种（`SourceUnitKind` 共 13 种，**未暴露 `proof_step`**）；**未暴露 `local_references`**；`source_unit` 的 `proof` 不能代替共享证明 |
| `source_relation` | 是 | 是 | 是 | `SourceUnitRelation` | 仅接受 `DiscoveryRelationKind` **6** 种（`proves/solves/hints/explains/cites/applies_method`，不含 `states/has_part/poses`）。创建/编辑走 `proposed_relations`，退役兼容两数组 |
| `semantic_entity` | 是 | 限字段 | 是 | `SemanticEntity` | 仅开放 `concept`、`declaration`、`theory`、`problem_schema`（后二者含结构化守卫、分支、排除项） |
| `dialect_scope` | 是 | 限字段 | 是 | `DialectScope` | 含约定与内嵌 `local_symbols`（无独立 `symbol_id`）；**`parent_scope` 当前硬阻断必须为 `null`**；不得塞入证明分支临时假设 |
| `alignment` | 是 | 限字段 | 是 | `Alignment` | **仅限 `SourceSemanticUnit` → `SemanticEntity`**；含 `target_branches`、参数/项号映射、损失与 `evidence_spans`；端点不可改 |
| `debt` | 是 | 限字段 | 是 | `Debt` | `attached_to` **仅限 4 类**（`Alignment`、`SemanticEntity`、`RepresentationCore`、`RepresentationBinding`）；Agent 最多写 `claimed_paid` |
| `representation_core` | 是 | 限字段 | 是 | `RepresentationCore` | 共享 `R` 载体、算子、不变量与 `represented_object`（仅限 `SemanticEntity`）。*注：当前白名单误允许直接 `edit` `carrier`/`binders`，见 §2.2* |
| `representation_binding` | 是 | 限字段 | 是 | `RepresentationBinding` | `DialectScope` → `RepresentationCore`；含 `symbol_map`、指标适配与 `lost_information`；无 `theory_adapter` / `operational_profile` 引用 |

> `source_relation` 走 `proposed_relations`，其余 8 类走 `proposed_objects`。6 类语义对象均以 `PayloadShape::Entity` 存储（`Alignment` 与 `RepresentationBinding` 为可修订实体，由图投影画为边）。

### 2.2 现行接口明确无法表达的请求清单

以下每一项均已在源码中核实，当前调用 `propose_changes` 必然失败或被迫退化为不可校验的自由文本：

1. **创建共享数学对象、共享证明、共享方法模式**：`semantic_kind` 为 `mathematical_object`、`proof`、`method_pattern` 时在 [semantic.rs](../../crates/mathscape-mcp/src/tools/propose/semantic.rs) 被直接以 `kind_not_supported` 拒绝。
2. **表达局部证明上下文、分支假设与证明状态/过渡**：`ProofContext`、`ProofState`、`ProofTransition`、`ExpressionCandidate` 无任何领域载荷结构体，也无 `propose_changes` 分派，无法表达 $ax=b$ 的 $a=0$ 与 $a \neq 0$ 分支隔离，也无法记录未完全形式化的目标表达式。
3. **声明或修订来源单元的 `LocalReference`**：[unit.rs](../../crates/mathscape-domain/src/source/unit.rs) 已定义 `LocalReference` 及 5 态（`unresolved | candidate | resolved | ambiguous | broken`），但 [map_edit.rs](../../crates/mathscape-domain/src/map_edit.rs) 的 `SourceUnitDraft` 与 `SourceUnitChanges` 完全未暴露该字段，导致“参看定义 4.1.2”一类未闭环引用只能丢弃或塞进顶层无结构 `unresolved` 数组。
4. **表达跨教材细粒度原文证明步**：`SourceUnitKind::ProofStep` 未进入 `DiscoveryUnitKind`，且 `SourceUnitRelationKind::States` / `Poses` 未进入 `DiscoveryRelationKind`。
5. **建立 `DialectScope` 继承树**：[semantic_plan.rs](../../crates/mathscape-orchestrator/src/semantic_plan.rs) 明确拦截 `parent_scope.is_some()`，返回 `invalid_arg`（“第一期约定卡没有继承树，parent_scope 必须为 null”），章→节→例题的增量方言只能重复抄写约定。
6. **把 `LocalSymbol`、`ExpressionCandidate` 或另一 `SemanticEntity` 作为 `Alignment.source`**：`expected_kinds("alignment_source")` 硬编码为 `&["SourceSemanticUnit"]`，无法表达跨书两个共享概念/定理之间的显式差异 Claim，也无法单独对齐某域内的一个局部符号。
7. **在多条 `Alignment` 间复用跨理论/跨章节适配器（`TheoryAdapter`）**：每条对齐线只能重复填写 `parameter_map` / `term_index_map` / `required_assumptions`。
8. **挂接非原文证据（`Evidence`）**：`expected_kinds("evidence_span")` 硬编码为 `&["SourceSpan"]`；虽然仓库已具备 `sage.probe`（签发 `mathscape:sage-receipt/<64-hex>`）、`lean.check`、`scene.propose`（`mathscape:scene/<sha256>`）与 `sketch.propose`（`mathscape:sketch/<sha256>`），但地图对象无法用结构化证据节点引用这些计算回执或反例见证。
9. **在固定 `RepresentationCore` 上切换任务/学习者成本与粒度（`OperationalProfile`）**：`RepresentationBinding` 无法引用 `OperationalProfile`，只能把成本和粒度混写进 `plain_note`。
10. **表达固定表示内 AND 推理超边（`D`）、跨表示运输（`T`）与可展开宏（`X`）**：`Inference`、`Transport`、`Macro` 均无结构体与写入口；“数列 $\to$ 形式幂级数 $\to$ 提取系数”的回程与单向性只能塞进自由文本。
11. **把 `Debt` 或反例精确挂到某一步证明、某条运输或某条原文单元**：`expected_kinds("attached_to")` 硬编码为 `&["Alignment", "SemanticEntity", "RepresentationCore", "RepresentationBinding"]`，且 `FailureMode` 仅含 `theorem | statement | route`。
12. **读侧与检索同步缺口（影响 E0 判定标准第 3 条）**：[graph.rs](../../crates/mathscape-mcp/src/tools/graph.rs) 的 `NODE_KINDS` 仅列 9 项、`SEMANTIC_ONLY_EDGE_TYPES` 仅列 8 项；[search.rs](../../crates/mathscape-mcp/src/tools/search.rs) 的 `kinds` 仅列 8 项。新增写入种类必须在同一切片同步开放读回与邻域投影。
13. **已有实现的两个隐性硬化项（E1–E4 顺手修复）**：
    - `MapEditPayload::entity_kind()`（[map_edit.rs](../../crates/mathscape-domain/src/map_edit.rs)）对未知 `payload_kind` 使用 `.unwrap_or(EntityKind::SourceSemanticUnit)` 静默降级，必须改为显式报错或全覆盖 `match`；
    - `RepresentationCore` 当前 `EDITABLE` 白名单允许直接修改 `carrier` 与 `binders`（[semantic.rs](../../crates/mathscape-mcp/src/tools/propose/semantic.rs)），与 EMIR §6.4“载体本质变化应新建 `R`”存在张力，建议在 E4 接入 `Transport` 前收紧为仅允许改标签/描述/说明或记录迁移告警。

---

## 3. 32 类 `EntityKind` 全量裁决矩阵

分类标签严格四选一：`独立条目` / `可定位的内嵌字段` / `可追溯派生` / `系统签发`。  
外部研究规范不随本仓库分发，下文引用其章节号（如 EMIR v0.2 §6.5、RDTX §9.2）时已将裁决所需的完整语义展开。所有 JSON 样例均为 `propose_changes` 的单条 `proposed_objects` 候选形态（省略同提案中其余前置条目，遵守 `deny_unknown_fields` 风格；`$new:<local_ref>` 为同提案引用语法；`mathscape:<kind>/...` 为示意稳定 ID）。

### 3.1 总览计数（32/32 精确闭环）

| 分组 | 数量 | 涵盖 `EntityKind`（共 32） | 另含非顶层项 | 归属批次 |
| --- | ---: | --- | --- | --- |
| 已有基线 | 9 | `SourceSpan`, `SourceSemanticUnit`, `SourceUnitRelation`, `SemanticEntity`, `DialectScope`, `Alignment`, `Debt`, `RepresentationCore`, `RepresentationBinding` | — | 已开放（随 E1–E4 补强） |
| E1 共享子类 | 0（复用 `SemanticEntity`） | — | `mathematical_object`, `proof`, `method_pattern` | E1 |
| E2 证明局部 | 4 | `ProofContext`, `ProofState`, `ProofTransition`, `ExpressionCandidate` | `LocalAssumption` | E2 |
| E3 局部语义/证据/适配 | 4 | `LocalSymbol`, `TheoryAdapter`, `Evidence`, `OperationalProfile` | `LocalReference` | E3 |
| E4 R/D/T/X 演绎 | 3 | `Inference`, `Transport`, `Macro` | `ExtensionEvent`（派生） | E4 |
| 系统签发 | 12 | `SourceWork`, `SourceEdition`, `SourceArtifact`, `IngestionRequest`, `IngestionResult`, `ConversionRun`, `DocumentIndex`, `RegionCandidate`, `MapBuildUnit`, `BoundaryIssue`, `ParseIssue`, `QualityReport` | `FormalArtifact`、计算回执、`TrustRecord`、人工决定 | 只读引用 |
| **合计** | **32** | **无遗漏、无重复** | — | — |

### 3.1.1 已开放 9 类的补强边界与裁决状态

9 类已开放对象均保持 `独立条目`，仅记录 E1–E4 需追加的兼容性补强（全部可选字段，旧载荷零破坏）：

| `EntityKind` | 提案 `kind` | 当前稳定 ID 前缀 | E1–E4 计划补强 | 状态 |
| --- | --- | --- | --- | --- |
| `SourceSpan` | `source_span` | 内容寻址（`mathscape:span/...`） | 维持只创建（原文证据不可变；仅随登记撤回治理退役） | 已开放·保留 |
| `SourceSemanticUnit` | `source_unit` | `mathscape:source-unit/...`（由来源登记/提案生成） | E3 暴露 `local_references` 与 `ref_id`（已裁决）；是否开放 `DiscoveryUnitKind::ProofStep` 在 E3 PR 评估；退役仍走登记撤回 | `已裁决（待 E3 实现）` |
| `SourceUnitRelation` | `source_relation` | 关系记录 ID | 是否在 E3 补开放 `states` / `poses`（`has_part` 继续由 `parent` 派生）在 E3 PR 评估 | `已开放（E3 评估补强）` |
| `SemanticEntity` | `semantic_entity` | `mathscape:semantic-entity/<64-hex>` | E1 新增 3 个 `semantic_kind`（见 §3.2）；E3 为 `ExclusionSpec` 增可选 `evidence_refs` | `已裁决（待 E1 实现）` |
| `DialectScope` | `dialect_scope` | `mathscape:dialect-scope/<64-hex>` | E3 开放 `parent_scope`（判环 `scope_cycle`）；`local_symbols[]` 增可选/稳定 `symbol_id` | `已裁决（待 E3 实现）` |
| `Alignment` | `alignment` | `mathscape:alignment/<64-hex>` | E3 扩展 `source` 支持 `LocalSymbol` / `ExpressionCandidate` / `SemanticEntity`；增可选 `theory_adapter`、`target_guards`（`E-H1`）、`evidence_refs` | `已裁决（待 E3 实现）` |
| `Debt` | `debt` | `mathscape:debt/<64-hex>` | E2/E3/E4 扩展 `attached_to` 与 `paid_by[].ref` 覆盖证明局部、证据、适配器与 D/T/X；`FailureMode` 是否增 `step` / `branch` / `transport` 在 E4 PR 评估 | `已裁决（待 E2–E4 实现）` |
| `RepresentationCore` | `representation_core` | `mathscape:representation-core/<64-hex>` | `represented_object` 兼容 `mathematical_object`；增可选 `default_profile`；是否将 `carrier`/`binders` 移出 `edit` 白名单在 E4 PR 评估 | `已裁决（待 E3/E4 实现）` |
| `RepresentationBinding` | `representation_binding` | `mathscape:representation-binding/<64-hex>` | E3 增可选 `theory_adapter`、`operational_profile`、`evidence_refs`，以及 `symbol_map[].symbol_id`（见 `E-H3`） | `已裁决（待 E3 实现）` |

---

### 3.2 E1：共享实体缺失子类（复用 `SemanticEntity` / `semantic_entity`）

三者沿用 `mathscape:semantic-entity/<64-hex>`、`PayloadShape::Entity` 与服务端 `semantic_trust()`（初始 `proof = none`、`typing = unchecked`），与现有 `concept | declaration | theory | problem_schema` 共享检索与退役保护机制。

#### E1.1 `mathematical_object`（共享数学对象）

- **分类与理由**：`独立条目`（作为 `SemanticEntity` 的 `semantic_kind = "mathematical_object"`，对照 EMIR v0.2 §7.1）。用于承载“具体但跨来源复用的数学个体”（如 Fibonacci 数列 $(F_n)_{n\ge 0}$、群 $S_3$、常数 $\varphi$），区别于泛概念族 `concept`（“递推数列”）和命题/定义 `declaration`（“Fibonacci 递推定义”），也是 `RepresentationCore.represented_object` 的精确目标。
- **身份与修订**：`semantic_kind` 与 `mathematical_object.canonical_type`、`defining_declaration`、`parameters`、`defining_properties` 为身份字段（不可 `edit`，同名不同域须建新对象并可挂 `incompatible_with` / `overlaps_with` 对齐）；`preferred_labels`、`aliases`、`plain_label`、`home_theory`、`conventions`、`mathlib_baseline`、`description`、`uses_entities`、`exclusions`、`evidence_refs` 支持 `edit`；支持 `retire`（仍有活动 `Alignment` 或 `RepresentationCore.represented_object` 指向时阻断或提示）。
- **端点与引用**：`home_theory` → `SemanticEntity(theory)`（除 `theory` 外按现行契约 §S2.2 必填）；`defining_declaration` → 可选 `SemanticEntity(declaration)`；`concept` → 可选 `SemanticEntity(concept)`；`evidence_refs` → `Evidence`（E3 开放）。
- **读回与重开**：`graph.get`、`graph.neighborhood`（合成 `in_theory` / `defined_by` / `of_concept` / `uses_entity` 边）、`workspace.search(kinds=["semantic_entity"], semantic_kind="mathematical_object")`。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E1.1 候选 JSON：有效请求 / 失败请求（<code>mathematical_object</code>）</summary>

有效请求（定义具体数列 $a_0 = 1, a_{n+1} = 2a_n$，不与“几何数列”概念族混同）：

```json
{
  "local_ref": "e.obj.pow2_seq",
  "kind": "semantic_entity",
  "op": "create",
  "payload": {
    "semantic_kind": "mathematical_object",
    "home_theory": "mathscape:semantic-entity/1111111111111111111111111111111111111111111111111111111111111111",
    "preferred_labels": [
      { "lang": "zh", "label": "以 1 为首项公比为 2 的数列" },
      { "lang": "en", "label": "Geometric sequence a_0 = 1, a_{n+1} = 2 a_n" }
    ],
    "plain_label": "数列 (1, 2, 4, 8, ...)",
    "mathematical_object": {
      "concept": "mathscape:semantic-entity/2222222222222222222222222222222222222222222222222222222222222222",
      "parameters": [],
      "canonical_type": { "text": "$\\mathbb{N} \\to \\mathbb{Q}$" },
      "defining_declaration": "$new:e.decl.pow2_rec",
      "defining_properties": [
        { "text": "$a_0 = 1$" },
        { "text": "$\\forall n \\in \\mathbb{N},\\ a_{n+1} = 2 a_n$" }
      ],
      "exclusions": [],
      "uses_entities": []
    }
  }
}
```

失败请求（试图省略 `mathematical_object` 主体并篡改保留字段 `trust`；预期诊断 `forbidden_trust_claim`、`missing_semantic_body`）：

```json
{
  "local_ref": "e.obj.bad",
  "kind": "semantic_entity",
  "op": "create",
  "payload": {
    "semantic_kind": "mathematical_object",
    "preferred_labels": [{ "lang": "zh", "label": "某个数列" }],
    "trust": { "proof": "verified" }
  }
}
```

</details>

#### E1.2 `proof`（共享证明）

- **分类与理由**：`独立条目`（`SemanticEntity` 的 `semantic_kind = "proof"`，对照 EMIR v0.2 §7.1 / §7.3）。原书一段 `source_unit(kind="proof")` 只记录“某书某页写了什么”；同一共享定理可以有多种共享证明路线（如 Binet 公式的归纳法 vs 母函数法），且不同教材的证明单元可通过 `Alignment` 指向同一共享 `proof`。
- **身份与修订**：`proof.target_declaration`（必填）、`proof.proof_strategy_kind`（`direct | induction | contradiction | case_split | generating_function | transport | constructive | other`）、`proof.required_assumptions`、`proof.root_state`（E2 接入后可填）为身份字段；`preferred_labels`、`aliases`、`plain_label`、`home_theory`、`outline_steps`、`transition_refs`、`terminal_state_refs`、`uses_entities`、`method_patterns_used`、`formal_evidence_refs`（E3）、`description` 支持 `edit`；支持 `retire`。
- **分期边界（避免半成品冒充覆盖）**：E1 仅允许填写 `target_declaration`、结构化 `outline_steps`（自然语言+公式大纲）、`source_unit` 对齐与 `uses_entities`；**`root_state` / `transition_refs` / `inference_refs` 等到 E2/E4 落地后再开放**，且在未绑定 `transition_refs` 时服务端派生只读字段 `structural_completeness = "outline_only"`。
- **端点与引用**：`target_declaration` → `SemanticEntity(declaration)`（必填，否则 `missing_target_declaration`；不得指向 `SourceSemanticUnit`）；`root_state` / `terminal_state_refs` → `ProofState`（E2）；`transition_refs` → `ProofTransition`（E2）；`uses_entities` → `SemanticEntity`；`method_patterns_used` → `SemanticEntity(method_pattern)`。
- **读回与重开**：`graph.get`、`graph.neighborhood`（合成 `proves_declaration`、`uses_method`、`uses_entity`、`has_proof_step` 边）、`workspace.search(kinds=["semantic_entity"], semantic_kind="proof")`。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E1.2 候选 JSON：有效请求 / 失败请求（<code>proof</code>）</summary>

有效请求（E1 大纲态共享证明；E2 后再通过 `edit` 或新建版本挂载 `transition_refs`）：

```json
{
  "local_ref": "e.proof.pow2_ogf",
  "kind": "semantic_entity",
  "op": "create",
  "payload": {
    "semantic_kind": "proof",
    "home_theory": "mathscape:semantic-entity/1111111111111111111111111111111111111111111111111111111111111111",
    "preferred_labels": [
      { "lang": "zh", "label": "用普通母函数求 a_n = 2^n 的证明" }
    ],
    "proof": {
      "target_declaration": "$new:e.decl.pow2_closed",
      "proof_strategy_kind": "generating_function",
      "required_assumptions": [
        { "text": "工作在形式幂级数环 $\\mathbb{Q}[[x]]$ 内，不涉及实数代值收敛" }
      ],
      "outline_steps": [
        { "step_id": "s1", "summary": { "text": "定义 $A(x) = \\sum_{n\\ge 0} a_n x^n$" } },
        { "step_id": "s2", "summary": { "text": "将递推 $a_{n+1}=2a_n$ 乘 $x^{n+1}$ 求和得 $(1-2x)A(x)=1$" } },
        { "step_id": "s3", "summary": { "text": "在 $\\mathbb{Q}[[x]]$ 中取逆并比较 $[x^n]$ 系数得 $a_n = 2^n$" } }
      ],
      "uses_entities": ["$new:e.decl.pow2_rec"]
    }
  }
}
```

失败请求（把原书 `source_unit` 直接当成 `target_declaration`、省略步骤大纲，并试图直接篡改 `trust`；预期诊断 `invalid_reference_kind`、`empty_outline_steps`、`forbidden_trust_claim`）：

```json
{
  "local_ref": "e.proof.bad",
  "kind": "semantic_entity",
  "op": "create",
  "payload": {
    "semantic_kind": "proof",
    "preferred_labels": [{ "lang": "zh", "label": "原书第 12 页证明" }],
    "trust": { "proof": "verified" },
    "proof": {
      "target_declaration": "mathscape:source-unit/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      "proof_strategy_kind": "direct",
      "outline_steps": []
    }
  }
}
```

</details>

#### E1.3 `method_pattern`（共享方法模式）

- **分类与理由**：`独立条目`（`SemanticEntity` 的 `semantic_kind = "method_pattern"`，对照 EMIR v0.2 §7.5）。“母函数法解线性递推”“放大法”“分步法”先存为来源局部 `source_unit(kind="method")`，只有在识别出稳定参数、适用前提、失败边界与多个实例后，才升格为共享 `method_pattern`；它侧重**人类理解与方法检索**，与 E4 可展开的 `Macro`（X）通过可选 `macro_refs` 关联但不互相替代。
- **身份与修订**：`method_pattern.parameters`、`applicability_guards`、`input_contract`、`output_contract`、`promotion_status`（`candidate_single_instance | promoted_multi_instance`，服务端按去重后 `instance_refs` 数量派生，禁止 Agent 自写！）为身份/受控字段；`preferred_labels`、`aliases`、`plain_label`、`home_theory`、`skeleton_steps`、`instance_refs`、`trigger_cues`（`StructuredText[]`，可选，见 `E-H2`）、`uses_representations`、`exclusions`、`macro_refs`（E4）、`uses_entities`、`description` 支持 `edit`；支持 `retire`。
- **防“单次技巧无条件泛化”硬规则**：
  - `applicability_guards` 必须非空（否则 `missing_applicability_guard`）；
  - `instance_refs` 至少 1 条（指向 `SemanticEntity(proof)` 或 `SourceSemanticUnit(proof|solution|method)`）；**仅有 1 条实例时不得标记为已升格**，服务端强制 `promotion_status = "candidate_single_instance"` 并产出审核提醒 `warn: single_instance_method_pattern`；至少 2 条**彼此独立**的实例（不同 `target_declaration` 或不同 `problem` 单元）才可升格为 `promoted_multi_instance`。
- **端点与引用**：`instance_refs` → `SemanticEntity(proof)` / `SourceSemanticUnit`；`macro_refs` → `Macro`（E4）；`uses_representations` → `RepresentationCore`。
- **读回与重开**：`graph.get`、`graph.neighborhood`（`instantiated_by`、`implemented_by_macro`、`uses_representation`）、`workspace.search(kinds=["semantic_entity"], semantic_kind="method_pattern")`。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E1.3 候选 JSON：有效请求 / 失败请求（<code>method_pattern</code>）</summary>

有效请求（含 2 个独立递推实例与明确适用前提及失败排除）：

```json
{
  "local_ref": "e.method.ogf_linrec",
  "kind": "semantic_entity",
  "op": "create",
  "payload": {
    "semantic_kind": "method_pattern",
    "home_theory": "mathscape:semantic-entity/1111111111111111111111111111111111111111111111111111111111111111",
    "preferred_labels": [
      { "lang": "zh", "label": "常系数线性递推的普通母函数解法" }
    ],
    "method_pattern": {
      "parameters": [
        { "name": "k", "type": "ℕ", "role": "parameter" },
        { "name": "R", "type": "Field", "role": "parameter" }
      ],
      "applicability_guards": [
        {
          "guard_id": "finite_const_coeff",
          "predicate": { "text": "递推为有限阶 $k \\ge 1$ 常系数线性递推，且已给出前 $k$ 项初值" }
        }
      ],
      "input_contract": { "text": "满足 $\\sum_{j=0}^{k} c_j a_{n+j} = 0$（$c_k \\ne 0$）的数列及初值 $a_0,\\dots,a_{k-1}$" },
      "output_contract": { "text": "有理形式幂级数 $A(x) = P(x)/Q(x)$ 及系数提取表达式 $[x^n]A(x)$" },
      "skeleton_steps": [
        { "step_id": "encode", "summary": { "text": "用普通母函数 $A(x) = \\sum_{n\\ge 0} a_n x^n$ 编码数列" } },
        { "step_id": "solve_alg", "summary": { "text": "按 $x^{n+k}$ 配齐指标求和，代入初值解出 $Q(x)A(x)=P(x)$" } },
        { "step_id": "extract", "summary": { "text": "部分分式分解并提取 $[x^n]$ 系数还原 $a_n$" } }
      ],
      "instance_refs": [
        "$new:e.proof.pow2_ogf",
        "mathscape:semantic-entity/3333333333333333333333333333333333333333333333333333333333333333"
      ],
      "exclusions": [
        {
          "case": { "text": "递推系数含 $n$（如 $a_{n+1} = (n+1)a_n$）" },
          "kind": "out_of_scope",
          "reason": "会导出微分方程而非纯代数方程 $Q(x)A(x)=P(x)$，需改用指数母函数或 ODE 路线"
        }
      ]
    }
  }
}
```

失败请求（无适用前提、无实例、且试图自填 `promotion_status`；预期诊断 `missing_applicability_guard`、`missing_instance_refs`、`forbidden_server_field`）：

```json
{
  "local_ref": "e.method.bad",
  "kind": "semantic_entity",
  "op": "create",
  "payload": {
    "semantic_kind": "method_pattern",
    "preferred_labels": [{ "lang": "zh", "label": "万能母函数法" }],
    "method_pattern": {
      "parameters": [],
      "applicability_guards": [],
      "input_contract": { "text": "任意数列" },
      "output_contract": { "text": "闭式通项" },
      "instance_refs": [],
      "promotion_status": "promoted_multi_instance"
    }
  }
}
```

</details>

---

### 3.3 E2：证明局部结构（4 类 `EntityKind` + `LocalAssumption`）

> 对应 **E-D2**。核心铁律（EMIR v0.2 §6.5–§6.6、§11.3 不变量 15/18）：**证明局部变量、临时假设、见证与分支进入 `ProofContext`，绝不污染 `DialectScope`；`ProofContext` 与 `ProofState` 不可变，兄弟分支共享 `parent_context` 而不互相可见**。主地图 `heuristic` / `semantic_only` 预设默认不平铺这些节点，避免画布爆炸；它们通过 `proof_detail` 视图、`graph.get` 与 `graph.neighborhood(preset="raw")` 完整可读。

#### E2.1 `ProofContext`（不可变证明上下文差量）

- **分类与理由**：`独立条目`（候选 `kind = "proof_context"`，前缀 `mathscape:proof-context/<64-hex>`）。持久化差量链表/树，避免每一步复制整套上下文。
- **身份与修订**：**只支持 `create` 与 `retire`，不支持 `edit`**（理由：EMIR §11.3 不变量 18 强制不可变；修改假设必须建新分支上下文）。服务端按 `(parent_context, dialect_scope, representation_binding, canonical(introduced_locals), canonical(introduced_assumptions), sorted(discharged_assumptions))` 计算 `effective_context_hash`（服务端只读，禁止 Agent 提交），用于去重提示或驻留复用；`parent_context` 环路在规划期以 `context_cycle` 阻断；`discharged_assumptions` 只能引用自身祖先链上存在的假设。
- **端点与引用**：`parent_context` → 可选 `ProofContext`；`dialect_scope` → 必填 `DialectScope`；`representation_binding` → 可选 `RepresentationBinding`；`introduced_assumptions[].expression` → 可选 `ExpressionCandidate`。
- **读回与重开**：`graph.get`、`graph.neighborhood`（`child_of_context`、`in_dialect_scope`、`uses_binding`、`has_state`）；读接口附加服务端物化的 `effective_assumptions`（沿父链展开并剔除已释放项）。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

#### E2.1a `LocalAssumption`（非顶层 `EntityKind`，证明局部假设）

- **分类与理由**：`可定位的内嵌字段`（置于 `ProofContext.introduced_assumptions[]`，寻址片段键 `<proof_context_id>#asm/<assumption_id>`）。
- **等价独立性证明**：
  - **独立定位**：`assumption_id` 在同一 `ProofContext` 内唯一（重复报 `duplicate_assumption_id`）；后续 `ProofTransition` 的 `used_assumptions`、`Debt` 说明及回执引用均可精确指向 `{"proof_context": "<id>", "assumption_id": "<aid>"}`；
  - **独立追溯**：每条携带 `explicitness`（`explicit | inherited | conventional | inferred`，后两者不得自动视为已确认）、可选 `expression`（`ExpressionCandidate`）与 `evidence_refs`；
  - **作用域与修订**：因 `ProofContext` 不可变，修订一条假设等价于从同一 `parent_context` 派生新 `ProofContext` 并退役旧分支；`discharged_by` 不回写旧 `ProofContext`（遵守“后提交引用先提交”），而由子 `ProofContext.discharged_assumptions` 或 `ProofTransition.discharges_assumptions` 反查。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E2.1 / E2.1a 候选 JSON：有效请求 / 失败请求（<code>proof_context</code>）</summary>

有效请求（`ax = b` 的 `a != 0` 分支上下文）：

```json
{
  "local_ref": "ctx.nonzero",
  "kind": "proof_context",
  "op": "create",
  "payload": {
    "parent_context": "$new:ctx.root",
    "dialect_scope": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
    "representation_binding": null,
    "branch_label": "a != 0",
    "introduced_locals": [],
    "introduced_assumptions": [
      {
        "assumption_id": "a_ne_0",
        "surface_statement": { "text": "$a \\ne 0$" },
        "expression": "$new:expr.a_ne_0",
        "explicitness": "explicit"
      }
    ],
    "discharged_assumptions": []
  }
}
```

失败请求（尝试 `edit` 不可变的 `proof_context` 或构造自环 `parent_context`；预期诊断 `operation_not_supported` / `context_cycle`）：

```json
{
  "local_ref": "ctx.cycle",
  "kind": "proof_context",
  "op": "create",
  "payload": {
    "parent_context": "$new:ctx.cycle",
    "dialect_scope": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
    "branch_label": "self-loop",
    "introduced_locals": [],
    "introduced_assumptions": [],
    "discharged_assumptions": []
  }
}
```

</details>

#### E2.2 `ProofState`（证明状态）

- **分类与理由**：`独立条目`（候选 `kind = "proof_state"`，前缀 `mathscape:proof-state/<64-hex>`）。把“当前有效上下文”与“当前待证目标列表”绑定为一步推理的端点；目标改变但局部假设不变时，新建 `ProofState` 复用同一 `ProofContext`（EMIR §6.6）。
- **身份与修订**：**只支持 `create` 与 `retire`，不支持 `edit`**（理由：状态是 `ProofTransition` 与 `Inference` 的快照端点，原地修改会破坏既有证明步和回执的语义一致）。`goals` 允许为空数组（表示该分支已闭环，但仅当有闭环过渡或显式 `state_kind = "closed"` 且不得借此宣称 `TrustRecord.proof = verified`）。
- **端点与引用**：`context` → 必填 `ProofContext`；`goals` → 至少 1 项 `ExpressionCandidate`（`state_kind = "open"` 时）；`representation_binding` → 可选 `RepresentationBinding`；`source_unit` → 可选 `SourceSemanticUnit`。
- **读回与重开**：`graph.get`、`graph.neighborhood`（`in_context`、`has_goal`、`transition_in`、`transition_out`）。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E2.2 候选 JSON：有效请求 / 失败请求（<code>proof_state</code>）</summary>

有效请求：

```json
{
  "local_ref": "st.nonzero_start",
  "kind": "proof_state",
  "op": "create",
  "payload": {
    "context": "$new:ctx.nonzero",
    "state_kind": "open",
    "goals": ["$new:expr.solve_ax_b"],
    "representation_binding": null,
    "source_unit": null,
    "label": "a != 0 分支初始目标"
  }
}
```

失败请求（`state_kind = "open"` 却未提供 `goals`，且试图 `context` 指向 `DialectScope`；预期诊断 `invalid_reference_kind`、`empty_open_goals`）：

```json
{
  "local_ref": "st.bad",
  "kind": "proof_state",
  "op": "create",
  "payload": {
    "context": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
    "state_kind": "open",
    "goals": []
  }
}
```

</details>

#### E2.3 `ProofTransition`（中性证明过渡）

- **分类与理由**：`独立条目`（候选 `kind = "proof_transition"`，前缀 `mathscape:proof-transition/<64-hex>`）。EMIR §6.5 明确它是 **D/T/X 发现前的中性步骤记录**，支持一对一、一对多（`case_split`）和多对一（分支汇合）状态变换；也是“缺证/反例精确定位到一步”的锚点。
- **身份与修订**：`transition_kind`（`rewrite | case_split | apply | introduce | transport_step | close | other`）、`input_states`、`output_states` 为身份字段（不可 `edit`）；`operator_label`、`used_assumptions`、`instantiations`（可选 `[{ binder, value_expr, note }]`，见 `E-H3`）、`used_entities`、`discharges_assumptions`、`source_unit`、`evidence_refs`、`plain_note` 支持 `edit`；支持 `retire`。
- **作用域硬校验（防兄弟分支偷用假设）**：`used_assumptions` 中引用的每一条 `{"proof_context": C, "assumption_id": a}`，**`C` 必须位于所有对应输入状态 `context` 的祖先链（含自身）上且未被 `discharged_assumptions` 释放**，否则规划期直接以 `assumption_out_of_scope` 阻断！
- **端点与引用**：`input_states` → 非空 `ProofState[]`；`output_states` → `ProofState[]`（`close` 可为空）；`evidence_refs` → `Evidence[]`（无内核证书时 **允许创建**，但 `TrustRecord.proof` 保持 `none`，且不阻断——“缺证书”与“结构非法”严格分开！）。
- **读回与重开**：`graph.get`、`graph.neighborhood`（`from_state`、`to_state`、`supported_by`、`in_proof`、`debt_on`）。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E2.3 候选 JSON：有效请求 / 失败请求（<code>proof_transition</code>）</summary>

有效请求（在 `a != 0` 分支内合法使用 `a_ne_0` 进行除法；无证书时可暂存并保持 `proof = none`）：

```json
{
  "local_ref": "tr.div_a",
  "kind": "proof_transition",
  "op": "create",
  "payload": {
    "transition_kind": "apply",
    "input_states": ["$new:st.nonzero_start"],
    "output_states": ["$new:st.nonzero_done"],
    "operator_label": "两边同除以非零元素 a",
    "used_assumptions": [
      { "proof_context": "$new:ctx.nonzero", "assumption_id": "a_ne_0" }
    ],
    "used_entities": [],
    "discharges_assumptions": [],
    "evidence_refs": [],
    "plain_note": "由域中非零元存在乘法逆元，两边左乘 a^{-1} 得 x = b/a。"
  }
}
```

失败请求（在 `a = 0` 分支偷用兄弟分支 `ctx.nonzero` 的 `a_ne_0`；预期诊断 `assumption_out_of_scope`）：

```json
{
  "local_ref": "tr.steal_assumption",
  "kind": "proof_transition",
  "op": "create",
  "payload": {
    "transition_kind": "apply",
    "input_states": ["$new:st.zero_start"],
    "output_states": ["$new:st.zero_bad"],
    "operator_label": "非法除以 a",
    "used_assumptions": [
      { "proof_context": "$new:ctx.nonzero", "assumption_id": "a_ne_0" }
    ]
  }
}
```

</details>

#### E2.4 `ExpressionCandidate`（带出处的表达式候选）

- **分类与理由**：`独立条目`（候选 `kind = "expression_candidate"`，前缀 `mathscape:expression-candidate/<64-hex>`）。EMIR §6.7 规定“仅保存 LaTeX 字符串不满足 EMIR 要求”：同一段 LaTeX 在不同 `DialectScope` / `ProofContext` 下可能有不同消歧 AST，且允许 `typed_ast_artifact` 为空（半形式化阶段）。
- **身份与修订**：`dialect_scope`、`proof_context`、`surface_latex` 为身份字段（不可 `edit`）；`candidate_status`（Agent 仅可写 `parsed | disambiguated | rejected`；**`typechecked` 为系统签发状态，禁止 Agent 写入**）、`parsed_ast_artifact`、`source_spans`、`symbol_refs`、`plain_note` 支持 `edit`；支持 `retire`。
- **端点与引用**：`dialect_scope` → 必填 `DialectScope`；`proof_context` → 可选 `ProofContext`；`source_spans` → 可选 `SourceSpan[]`（原书出现的公式可回链）；`symbol_refs` → 指向 `<dialect_scope>#sym/<symbol_id>` 或 `ctx` 局部变量；`typed_ast_artifact` / `typecheck_evidence` → 仅由服务端核验后写入。
- **读回与重开**：`graph.get`、`graph.neighborhood`（`in_dialect_scope`、`in_context`、`located_at`、`goal_of`）。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E2.4 候选 JSON：有效请求 / 失败请求（<code>expression_candidate</code>）</summary>

有效请求（未类型检查的候选表达式，允许 `typed_ast_artifact` 为空）：

```json
{
  "local_ref": "expr.a_ne_0",
  "kind": "expression_candidate",
  "op": "create",
  "payload": {
    "surface_latex": "a \\neq 0",
    "dialect_scope": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
    "proof_context": "$new:ctx.root",
    "source_spans": [],
    "candidate_status": "disambiguated",
    "plain_note": "系数 a 非零"
  }
}
```

失败请求（试图把未检查表达式直接标为 `typechecked`；预期诊断 `forbidden_candidate_status`）：

```json
{
  "local_ref": "expr.fake_checked",
  "kind": "expression_candidate",
  "op": "create",
  "payload": {
    "surface_latex": "x = b / a",
    "dialect_scope": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
    "candidate_status": "typechecked"
  }
}
```

</details>

---

### 3.4 E3：局部语义、证据、操作画像与跨域对齐

> 对应 **E-D3**。同时在 E3 开放 `DialectScope.parent_scope`（带 `scope_cycle` 环检测，支持章→节增量方言）以及 `Alignment.source` 扩展。

#### E3.1 `LocalSymbol`（局部符号）

- **分类与理由**：推荐 `可定位的内嵌字段`（沿用并增强 `DialectScope.local_symbols[]`，对照 [semantic/mod.rs](../../crates/mathscape-domain/src/semantic/mod.rs) 与 EMIR §6.3）。符号的意义严格隶属于其所在的 `DialectScope`；保持内嵌可避免每引入 1 个字母就多 1 张主地图卡片，同时兼容母函数双教材夹具。
- **等价独立性证明**：
  - **独立定位**：为 `LocalSymbolEntry` 增补域内唯一的 `symbol_id`（兼容旧数据：省略时服务端按规范化 `symbol` 字符串派生确定性只读键，新建推荐显式填写），外部通过结构化引用 `{"dialect_scope": "<id>", "symbol_id": "<sid>"}`（展示为 `<scope_id>#sym/<sid>`）寻址；不同 `DialectScope` 中的同名 `A(x)` 拥有完全不同的作用域对，绝不串义；
  - **独立追溯**：保留 `binder_role`（补齐 EMIR 的 `overloaded` / `notation` / `binder`）、`introduced_at`（`SourceSpan`）、`domain`、`local_type_candidates`（`ExpressionCandidate[]`）与 `evidence_spans`；
  - **独立修订与退役保护**：`EditDialectScope` 修改 `local_symbols` 时，服务端按 `symbol_id` 生成逐符号 diff（而非整数组覆盖）；若仍有活动 `Alignment` 或 `ExpressionCandidate` 引用某 `symbol_id`，删除该符号须在规划期报错 `referenced_local_symbol`（除非先修订/退役引用者）；
  - **升格备选**：若负责人裁决需要对单个符号直接挂 `Debt` 或跨多个 `DialectScope` 独立流转 `LifecycleStatus`，可在 E3 改为顶层 `local_symbol`（`mathscape:local-symbol/<64-hex>`）并保留 `DialectScope.local_symbols` 只读兼容视图。
- **读回与重开**：通过所属 `DialectScope` 的 `graph.get` 读回；`graph.neighborhood` 为指向该 `symbol_id` 的 `Alignment` 保留 `source_symbol_id` 标注。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E3.1 候选 JSON：有效请求 / 失败请求（<code>DialectScope.local_symbols</code>）</summary>

有效请求（在子 `DialectScope` 中声明 `g(t)`，同时示范 `parent_scope` 继承）：

```json
{
  "local_ref": "ds.ch1_sec3",
  "kind": "dialect_scope",
  "op": "create",
  "payload": {
    "label": "《灯塔》§1.3 约定（继承 §1）",
    "anchor_unit": "mathscape:source-unit/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "applies_to": "anchor_subtree",
    "parent_scope": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
    "conventions": [
      {
        "key": "notation",
        "subject": "g(t)",
        "value": "analytic",
        "text": "本节 g(t) 默认表示在 (-r, r) 内绝对收敛的实幂级数",
        "explicitness": "explicit"
      }
    ],
    "local_symbols": [
      {
        "symbol_id": "g_of_t",
        "symbol": "g(t)",
        "role": "series",
        "meaning": "带收敛半径 r > 0 的实解析幂级数",
        "domain": { "text": "$\\{t \\in \\mathbb{R} : |t| < r\\}$" },
        "evidence_spans": ["mathscape:span/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"]
      }
    ]
  }
}
```

失败请求（同一 `DialectScope` 内重复 `symbol_id`，或 `parent_scope` 指向自身形成环；预期诊断 `duplicate_local_symbol_id` / `scope_cycle`）：

```json
{
  "local_ref": "ds.bad_dup",
  "kind": "dialect_scope",
  "op": "create",
  "payload": {
    "label": "重复符号测试",
    "anchor_unit": "mathscape:source-unit/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "applies_to": "anchor_subtree",
    "parent_scope": "$new:ds.bad_dup",
    "conventions": [
      { "key": "other", "subject": "x", "value": "real", "text": "占位约定" }
    ],
    "local_symbols": [
      { "symbol_id": "x", "symbol": "x", "role": "variable", "meaning": "实变数" },
      { "symbol_id": "x", "symbol": "x", "role": "variable", "meaning": "形式未定元" }
    ]
  }
}
```

</details>

#### E3.1a `LocalReference`（非顶层 `EntityKind`，来源局部交叉引用）

- **分类与理由**：`可定位的内嵌字段`（`SourceSemanticUnit.local_references[]`，寻址键 `<unit_id>#ref/<ref_id>`）。[unit.rs](../../crates/mathscape-domain/src/source/unit.rs) 已有 `LocalReference` 类型与严格状态不变量（`resolved` 必须恰好 1 个目标、`unresolved` 必须 0 个目标），E3 只需补 `ref_id` 并暴露到 `SourceUnitDraft` / `SourceUnitChanges`。
- **防误判硬规则**：`status ∈ {unresolved, candidate, ambiguous, broken}` 的 `LocalReference` **绝不**投影为 `SourceUnitRelation(cites)` 依赖边；只有当用户或后续提案显式建立 `SourceUnitRelation(cites)` 时才视为书内依赖成立。
- **等价独立性证明**：按 `ref_id` 定位与 diff；`source_span` 必须归属同一 `SourceArtifact`；修订单元时保留历史 revision。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E3.1a 候选 JSON：有效请求 / 失败请求（<code>source_unit.local_references</code>）</summary>

有效请求（保存尚未摘录的“参看定义 4.1.2”为 `unresolved`）：

```json
{
  "local_ref": "u.remark_edit",
  "kind": "source_unit",
  "op": "edit",
  "target_id": "mathscape:source-unit/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
  "expected_revision": "sha256:0000000000000000000000000000000000000000000000000000000000000001",
  "changes": {
    "local_references": [
      {
        "ref_id": "def_4_1_2",
        "surface_form": "参看定义 4.1.2",
        "source_span": "mathscape:span/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
        "target_local_label": "定义 4.1.2",
        "candidate_targets": [],
        "status": "unresolved",
        "resolution_reason": "当前摘录未覆盖第 4 章，暂保留未解析引用"
      }
    ]
  }
}
```

失败请求（`status = "resolved"` 却给出 0 个或 2 个目标；预期诊断 `inconsistent_local_reference`）：

```json
{
  "local_ref": "u.remark_bad",
  "kind": "source_unit",
  "op": "edit",
  "target_id": "mathscape:source-unit/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
  "expected_revision": "sha256:0000000000000000000000000000000000000000000000000000000000000001",
  "changes": {
    "local_references": [
      {
        "ref_id": "def_4_1_2",
        "surface_form": "参看定义 4.1.2",
        "source_span": "mathscape:span/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
        "candidate_targets": [],
        "status": "resolved",
        "resolution_reason": "声称已解析但无目标"
      }
    ]
  }
}
```

</details>

#### E3.2 `Evidence`（结构化证据节点）

- **分类与理由**：`独立条目`（候选 `kind = "evidence"`，前缀 `mathscape:evidence/<64-hex>`，对照 EMIR §9.1）。当前地图只能引用 `SourceSpan`，无法把 `sage.probe` 精确计算/反例、`lean.check` 校验回执或结构化反例见证挂到证明步骤、运输边或 `Debt` 上。
- **签发权分离（核心安全边界）**：
  - `evidence_kind` 取值：`source_quote | computation | counterexample | llm_analysis | parser_output | typecheck | kernel_certificate | human_review`。
  - **Agent 可提议的种类**：`source_quote`（须带 `source_spans`）、`computation`（**必须**引用本地已存在的 `sage_receipt` ID，服务端校验存在性与 `exactness` 摘要）、`counterexample`（须带具体赋值/见证结构 `witness_summary`，若附计算结论须引 `sage_receipt` 或 `source_spans`；**必须**写明 `refutation_scope`：`step | branch | transport_direction | adapter | statement`）、`llm_analysis`（明确标注非证明、非证书）。
  - **服务端代填/受控种类**：`typecheck` 与 `kernel_certificate` 的 `evidence` 记录可由 Agent 提议“引用挂载”，但**必须**绑定服务端已签发的 `lean_receipt` ID 且服务端重校验其 `status == "passed"` 与目标摘要；禁止 Agent 自行捏造回执 ID 或内联伪造结果（否则 `invalid_receipt_ref` / `forbidden_evidence_kind`）。`parser_output` 与 `human_review` 仅由系统解析或用户显式审核动作签发。
  - **禁止“只剩一句说明”**：除 `llm_analysis` 外，`source_spans` 与 `receipt_refs` 至少一者非空（`counterexample` 若纯手工构造则须有非空 `witness_assignment` + `expected_vs_actual`，仍明确标记 `unverified_witness`）。
- **身份与修订**：`evidence_kind`、`receipt_refs`、`source_spans`、`refutation_scope`、`broken_guards`（可选 `["<guard_id>", ...]`，见 `E-H1`）、`witness_summary` 为身份字段；`summary`、`supports`（追加关联对象，或优先由被支持对象反指以保持依赖单向）、`caveats` 支持 `edit`；支持 `retire`。
- **端点与引用**：`supports` → 任意活动 `SemanticEntity` / `Alignment` / `ProofTransition` / `Inference` / `Transport` / `Macro` / `TheoryAdapter` / `Debt`；`source_spans` → `SourceSpan[]`；`receipt_refs` → 系统回执 store（`mathscape:sage-receipt/...`、Lean 校验回执、`mathscape:scene/...` / `mathscape:sketch/...` 仅作 `illustration`，不得冒充 `computation` 精确结论）。
- **读回与重开**：`graph.get`、`graph.neighborhood`（`evidences`、`backed_by_span`、`backed_by_receipt`）；前端审核页点击可直达原 `sage.probe` / `lean.check` 回执或原文 span。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E3.2 候选 JSON：有效请求 / 失败请求（<code>evidence</code>）</summary>

有效请求（`x = 1` 处代值发散的反例证据，由 `sage.probe` 回执支撑，作用范围严格限定在 `transport_direction`）：

```json
{
  "local_ref": "ev.x_eq_1_counterex",
  "kind": "evidence",
  "op": "create",
  "payload": {
    "evidence_kind": "counterexample",
    "supports": ["$new:t.fps_to_eval"],
    "refutation_scope": "transport_direction",
    "witness_summary": {
      "assignment": { "x": "1" },
      "expected_if_valid": "部分和 S_N(1) = sum_{k=0}^{N} 2^k = 2^{N+1}-1 收敛到 1/(1-2) = -1",
      "actual": "S_N(1) = 2^{N+1} - 1 -> +infty，发散且不等于 -1"
    },
    "source_spans": [],
    "receipt_refs": [
      {
        "kind": "sage_receipt",
        "id": "mathscape:sage-receipt/dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd"
      }
    ],
    "caveats": ["仅否定在 |x| >= 1/2 处做实数代值求和，不否定 Q[[x]] 内的形式恒等式 (1-2x)A(x)=1。"]
  }
}
```

失败请求（伪造 `kernel_certificate` 且不附任何回执或 span；预期诊断 `missing_verified_receipt`）：

```json
{
  "local_ref": "ev.fake_lean",
  "kind": "evidence",
  "op": "create",
  "payload": {
    "evidence_kind": "kernel_certificate",
    "supports": ["mathscape:semantic-entity/1111111111111111111111111111111111111111111111111111111111111111"],
    "source_spans": [],
    "receipt_refs": [],
    "caveats": []
  }
}
```

</details>

#### E3.3 `OperationalProfile`（操作画像）

- **分类与理由**：`独立条目`（候选 `kind = "operational_profile"`，前缀 `mathscape:operational-profile/<64-hex>`，对照 RDTX §7.3 / EMIR §6.4）。用于把“同一表示核 `R` 在不同任务、粒度（`L0 | L1 | L2 | custom`）或学习者/求解器成本下的使用方式”从 `RepresentationCore` 解耦出来，避免为了换粒度而克隆 `R`。
- **身份与修订**：`representation_core`、`granularity` 为身份字段；`label`、`preferred_operators`、`cost_notes`、`task_context`、`audience_kind`（`learner_intro | learner_proof | cas_probe | lean_kernel | general`）、`description` 支持 `edit`；支持 `retire`（仍有活动 `RepresentationBinding` 引用时阻断）。
- **端点与引用**：`representation_core` → 必填 `RepresentationCore`。
- **读回与重开**：`graph.get`、`graph.neighborhood`（`profile_of`、`used_by_binding`）。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E3.3 候选 JSON：有效请求 / 失败请求（<code>operational_profile</code>）</summary>

有效请求：

```json
{
  "local_ref": "op.fps_hand",
  "kind": "operational_profile",
  "op": "create",
  "payload": {
    "representation_core": "mathscape:representation-core/5555555555555555555555555555555555555555555555555555555555555555",
    "label": "形式幂级数·手算递推画像",
    "granularity": "L1",
    "audience_kind": "learner_intro",
    "preferred_operators": ["shift_mul_x", "formal_inverse_unit", "coeff"],
    "cost_notes": "对低阶常系数递推代换快；不鼓励在未建收敛域前做数值代入。",
    "task_context": "常系数线性递推求通项"
  }
}
```

失败请求（`representation_core` 指向 `SemanticEntity` 且 `granularity` 非法；预期诊断 `invalid_reference_kind`、`invalid_enum_value`）：

```json
{
  "local_ref": "op.bad",
  "kind": "operational_profile",
  "op": "create",
  "payload": {
    "representation_core": "mathscape:semantic-entity/1111111111111111111111111111111111111111111111111111111111111111",
    "label": "无效画像",
    "granularity": "L99"
  }
}
```

</details>

#### E3.4 `TheoryAdapter`（跨方言/跨理论适配器）

- **分类与理由**：`独立条目`（候选 `kind = "theory_adapter"`，前缀 `mathscape:theory-adapter/<64-hex>`，对照 EMIR §8.5）。当一章教材的几十条对齐共享同一套符号与约定翻译（例如 1-based → 0-based、实变数收敛级数 → 形式幂级数）时，把共同翻译提取为可复用 `TheoryAdapter`，单条 `Alignment` 或 `RepresentationBinding` 只需引用它并记录自己的差量与例外。
- **身份与修订**：`source`（`DialectScope` 或 `SemanticEntity(theory)`）、`target_theory`（`SemanticEntity(theory)`）、`directionality`（`one_way | partial_bidirectional | bidirectional`）为身份字段（不可 `edit`）；`label`、`symbol_map`、`assumption_map`、`required_guards`、`preserved_properties`、`lost_information`、`exceptions`、`evidence_refs`、`plain_note` 支持 `edit`；支持 `retire`（仍有活动 `Alignment` / `RepresentationBinding` 引用时阻断）。
- **硬校验（防无条件反转）**：
  - `directionality = "bidirectional"` 时，若未提供 `inverse_guards` 且 `lost_information` 非空，必须阻断 `contradictory_bidirectionality`；
  - 至少提供 `symbol_map` 或 `assumption_map` 之一非空（禁止空壳适配器冒充映射）。
- **端点与引用**：`source` → `DialectScope` 或 `SemanticEntity(theory)`；`target_theory` → `SemanticEntity(theory)`；`evidence_refs` → `Evidence[]` / `SourceSpan[]`。
- **读回与重开**：`graph.get`、`graph.neighborhood`（`adapts_from`、`adapts_to`、`applied_by`）。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E3.4 候选 JSON：有效请求 / 失败请求（<code>theory_adapter</code>）</summary>

有效请求（单向适配器：把实解析幂级数方言降维到形式幂级数理论，显式登记丢失收敛半径）：

```json
{
  "local_ref": "ta.analytic_to_fps",
  "kind": "theory_adapter",
  "op": "create",
  "payload": {
    "label": "实收敛幂级数 -> 形式幂级数（遗忘收敛域）",
    "source": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
    "target_theory": "mathscape:semantic-entity/1111111111111111111111111111111111111111111111111111111111111111",
    "directionality": "one_way",
    "symbol_map": [
      {
        "source_symbol": "g(t)",
        "target_expr": { "text": "$F(X) = \\sum_{n\\ge 0} a_n X^n \\in \\mathbb{R}[[X]]$" },
        "note": "遗忘实变数 t 的逐点求值，仅保留系数序列"
      }
    ],
    "assumption_map": [
      {
        "source_assumption": "存在 r > 0 使级数在 |t| < r 上绝对收敛",
        "target_assumption": "无收敛要求（仅需系数在 R 中）",
        "strength_change": "weakened"
      }
    ],
    "preserved_properties": ["逐项加法、柯西乘法、项号系数唯一性"],
    "lost_information": [
      {
        "short": "丢失收敛半径 r",
        "claim": "不能从形式恒等式反推任意实数点 t_0 处的级数收敛或可代值求值",
        "direction": "source_has_target_lacks"
      }
    ],
    "exceptions": [
      {
        "case": { "text": "需要在具体点 $t = t_0$ 处求数值和" },
        "reason": "必须先证明 $|t_0| < r$ 并在分析侧完成验证，不能直接通过本适配器反转"
      }
    ],
    "evidence_refs": []
  }
}
```

失败请求（带 `lost_information` 却宣称 `bidirectional` 且无反向守卫；预期诊断 `contradictory_bidirectionality`）：

```json
{
  "local_ref": "ta.bad_bidir",
  "kind": "theory_adapter",
  "op": "create",
  "payload": {
    "label": "非法双向适配",
    "source": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
    "target_theory": "mathscape:semantic-entity/1111111111111111111111111111111111111111111111111111111111111111",
    "directionality": "bidirectional",
    "symbol_map": [
      { "source_symbol": "g(t)", "target_expr": { "text": "$F(X)$" } }
    ],
    "lost_information": [
      {
        "short": "丢失收敛半径",
        "claim": "无收敛保证",
        "direction": "source_has_target_lacks"
      }
    ]
  }
}
```

</details>

#### E3.5 `Alignment` 源端扩展与适配器复用（既有 `alignment` 补强）

- **变更点**：保持 `Alignment` 为 `独立条目`（`PayloadShape::Entity`，投影为边）与稀疏对齐原则（两书优先分别指向共享实体 `C`，仅需记录特殊差异时才建共享实体间直接对齐；仍永久禁止无作用域 `same_as`）。在 E3 将 `source` 从仅 `SourceSemanticUnit` 扩展为支持：
  1. `SourceSemanticUnit`（保持原字符串格式兼容）；
  2. 可定位 `LocalSymbol`（`{"dialect_scope": "<id>", "symbol_id": "<sid>"}`，若 E-D3 改选顶层 `LocalSymbol` 则改为 `<local-symbol id>`）；
  3. `ExpressionCandidate`；
  4. `SemanticEntity`（此时 `source_context` 填写源端 `home_theory` 或显式 `uncontextualized` 理由）。
  同时新增可选 `theory_adapter`（指向 `TheoryAdapter`）、`target_guards`（可选 `["<guard_id>", ...]`，见 `E-H1`）与 `evidence_refs`（指向 `Evidence[]`）。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E3.5 候选 JSON：有效请求 / 失败请求（<code>alignment</code> 源端扩展与适配器复用）</summary>

有效请求（将局部符号 `g(t)` 通过 `ta.analytic_to_fps` 映射到共享 `SemanticEntity`）：

```json
{
  "local_ref": "a.sym_g_to_fps",
  "kind": "alignment",
  "op": "create",
  "payload": {
    "source": {
      "dialect_scope": "$new:ds.ch1_sec3",
      "symbol_id": "g_of_t"
    },
    "target": "mathscape:semantic-entity/1111111111111111111111111111111111111111111111111111111111111111",
    "relation": "notation_for",
    "source_context": { "dialect_scope": "$new:ds.ch1_sec3" },
    "theory_adapter": "$new:ta.analytic_to_fps",
    "evidence_spans": ["mathscape:span/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"],
    "status": "context_checked"
  }
}
```

失败请求（用无作用域 `same_as` 代替带条件对齐；预期诊断 `same_as_forbidden`）：

```json
{
  "local_ref": "a.bad_same_as",
  "kind": "alignment",
  "op": "create",
  "payload": {
    "source": "mathscape:semantic-entity/1111111111111111111111111111111111111111111111111111111111111111",
    "target": "mathscape:semantic-entity/2222222222222222222222222222222222222222222222222222222222222222",
    "relation": "same_as",
    "source_context": { "binding": "uncontextualized", "reason": "忽略差异" },
    "evidence_spans": []
  }
}
```

</details>

---

### 3.5 E4：推理 `D`、运输 `T`、宏 `X` 与条件/失败见证

> 对应 **E-D1** 与 **E-D4**。E4 严格区分“**操作角色（D/T/X）**”与“**中性证明步（`ProofTransition`）**”：三者均可引用底层 `ProofTransition` 作为见证，且彼此非互斥（一次复合步骤可同时产生 `Macro` 与 `Transport`）。三者均以 `PayloadShape::Entity` 存储。

#### E4.1 `Inference`（`D`，固定表示内的 AND 推理超边）

- **分类与理由**：`独立条目`（候选 `kind = "inference"`，前缀 `mathscape:inference/<64-hex>`，对照 RDTX §8）。一条 `Inference` 内的全部 `premises` 构成 **AND**；指向同一 `conclusion` 的多条 `Inference` 构成 **OR**。作为独立实体节点存储，可完整保存前提分组而不被普通二元边打散，且强制区分搜索方向（`goal_to_premises`）与证书方向（`premises_to_goal`）。
- **身份与修订**：`representation`（`RepresentationCore`）、`conclusion`（`ProofState`）、`premises`（`ProofState[]`，允许空数组表示公理/直接闭环，须与 `operator` 说明匹配）、`aggregation`（固定 `"AND"`）为身份字段；`level`（`tactic_level | kernel_level | macro_level`）、`operator_label`、`macro_ref`（`level = "macro_level"` 时必填）、`witness_transition`、`expands_to`（`Inference[]`，禁止环）、`evidence_refs`、`plain_note` 支持 `edit`；支持 `retire`。
- **认证与诊断分层**：
  - 服务端按 `evidence_refs` 是否含有效 `kernel_certificate` 自动派生只读 `certification_status`（`candidate | certified`），Agent **不得**直接写 `certified`；
  - `conclusion` 与 `premises` 若声明了 `representation_binding`，则必须属于同一 `representation`（跨表示须走 `Transport`，否则 `cross_representation_inference`）；
  - `conclusion` 出现在 `premises` 中时以 `self_cyclic_inference` 阻断；`expands_to` 成环以 `inference_expansion_cycle` 阻断。
- **端点与引用**：`conclusion` / `premises[]` → `ProofState`；`representation` → `RepresentationCore`；`witness_transition` → 可选 `ProofTransition`；`macro_ref` → 可选 `Macro`；`expands_to[]` → `Inference`；`evidence_refs[]` → `Evidence`。
- **读回与重开**：`graph.get`、`graph.neighborhood`（`concludes`、`has_premise`、`in_representation`、`expands_to`、`invokes_macro`、`witnessed_by`）。前端渲染必须同时标注“搜索方向”或“证书方向”（默认箭头按 `premises → conclusion` 证书方向并带 AND 汇合标记）。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E4.1 候选 JSON：有效请求 / 失败请求（<code>inference</code>）</summary>

有效请求（分情况汇总 AND 推理：由 `a = 0` 与 `a != 0` 两个子状态共同支撑根目标；无证书故服务端标为 `candidate`）：

```json
{
  "local_ref": "inf.ax_b_cases",
  "kind": "inference",
  "op": "create",
  "payload": {
    "representation": "mathscape:representation-core/6666666666666666666666666666666666666666666666666666666666666666",
    "conclusion": "$new:st.root",
    "premises": ["$new:st.zero_start", "$new:st.nonzero_start"],
    "aggregation": "AND",
    "level": "tactic_level",
    "operator_label": "排中律分情况：a = 0 或 a != 0",
    "witness_transition": "$new:tr.split_a",
    "evidence_refs": [],
    "plain_note": "两分支均解决后共同支撑原方程求解目标。"
  }
}
```

失败请求（试图把自身 `conclusion` 放进 `premises` 或把不同 `RepresentationCore` 的状态混进一条 `Inference`；预期诊断 `self_cyclic_inference` / `cross_representation_inference`）：

```json
{
  "local_ref": "inf.bad_cycle",
  "kind": "inference",
  "op": "create",
  "payload": {
    "representation": "mathscape:representation-core/6666666666666666666666666666666666666666666666666666666666666666",
    "conclusion": "$new:st.root",
    "premises": ["$new:st.root"],
    "aggregation": "AND",
    "level": "tactic_level",
    "operator_label": "循环论证"
  }
}
```

</details>

#### E4.2 `Transport`（`T`，跨表示运输）

- **分类与理由**：推荐 `独立条目`（候选 `kind = "transport"`，前缀 `mathscape:transport/<64-hex>`，对照 RDTX §9；完整对照见 **§4**）。与 `RepresentationBinding`（“某个来源方言如何写成一个 `R`”）不同，`Transport` 描述的是 **两个 `RepresentationCore`（$R \to R'$）之间的数学变换与重建契约**。
- **身份与修订**：`source_representation`、`target_representation`（禁止两者相同：同表示内请用 `Inference`，否则 `same_representation_transport`）、`transport_tier`（`goal_reduction | embedding | equivalence | theory_morphism | heuristic_analogy`）为身份字段；`label`、`forward_map`、`reverse_map`、`source_schema`、`target_schema`、`preconditions`（`GuardSpec[]`）、`preserved_invariants`、`lost_information`、`exclusions`（含可选 `evidence_refs`）、`rebuild_evidence_refs`、`reverse_evidence_refs`、`witness_transitions`、`plain_note` 支持 `edit`；支持 `retire`。
- **防单向静默反转与防虚标认证硬规则**：
  - `transport_tier = "equivalence"` 必须同时提供 `forward_map` 与 `reverse_map`（否则 `missing_reverse_map`）；
  - `transport_tier ∈ {goal_reduction, embedding, theory_morphism, heuristic_analogy}` 时，即使 `reverse_map` 为 `null`，任何引用该 `Transport` 反向还原的步骤若未指向带重建证据的 `reverse_map` 或另一条反向 `Transport`，必须报 `unidirectional_transport_reversal`；
  - 服务端按 `rebuild_evidence_refs` 是否含有效 `kernel_certificate` 自动派生只读 `verification_status`（`unverified_candidate | computation_checked | verified`）；无 `kernel_certificate` 时绝不标为 `verified`（RDTX §9.4）。
- **端点与引用**：`source_representation` / `target_representation` → `RepresentationCore`；`rebuild_evidence_refs` / `reverse_evidence_refs` → `Evidence[]`；`witness_transitions` → `ProofTransition[]`。
- **读回与重开**：`graph.get`、`graph.neighborhood`（投影为 `transports_from` / `transports_to` 跨表示有向边，主地图在 `RepresentationCore` 之间直接可见，并区分 `equivalence` 双向与 `one_way` 单向箭头）、`workspace.search(kinds=["transport"])`。
- **负责人结论**：`已裁决·采纳方案 A（待 E4 实现与 E5 核销，见 E-D1）`。

> `transport` 的完整有效/失败 JSON（含 `R_seq → R_fps` 与 `x = 1` 拒绝代值）直接展开在 **§4**，此处不重复占篇幅。

#### E4.3 `Macro`（`X`，可展开图扩展产物）

- **分类与理由**：`独立条目`（候选 `kind = "macro"`，前缀 `mathscape:macro/<64-hex>`，对照 RDTX §10）。区分三者：
  - `ExtensionEvent` → **`可追溯派生`**（由创建该 `Macro` 或 `SemanticEntity` 的 `ChangeSet` 接受记录与 `EntityHeader.generation_run` 直接回溯，不另建实体）；
  - `Macro` → 独立可复用产物；
  - 调用 `Macro` 的步骤 → `Inference(level="macro_level", macro_ref=...)`。
- **身份与修订**：`extension_kind`（`definitional | propositional | witness | interface | bridge | schema`）、`parameters`、`contract` 为身份字段；`label`、`declaration`（可选 `SemanticEntity(declaration)`）、`method_pattern`（可选 `SemanticEntity(method_pattern)`）、`expansion_refs`（`ProofTransition[]` / `Inference[]` / `Transport[]` / 外部可验证 `Evidence` 信任边界）、`trust_boundary_note`、`trigger_cues`（`StructuredText[]`，可选，见 `E-H2`）、`scope`（`local_proof | document | theory | library | global`）、`reuse_sites`（**由服务端从 `Inference.macro_ref` 反查派生，或允许可选非权威线索**）、`value_notes`（把 `validity` 与 `compression_value` / `transfer_value` / `pedagogical_value` 明确分离，不以正确性冒充压缩价值）、`evidence_refs` 支持 `edit`；支持 `retire`（仍有活动 `Inference.macro_ref` 引用时阻断或提示）。
- **硬校验（可展开性与防无限递归）**：
  - `expansion_refs` 与 `trust_boundary_note`（须附 `evidence_refs`）不得同时为空（否则 `unexpandable_macro`）；
  - 沿 `Macro → expansion_refs(Inference) → macro_ref` 做依赖图判环，成环直接以 `macro_cycle` 阻断；
  - `validity` 轴由服务端依据 `evidence_refs` 与 `expansion_refs` 是否含未结 `Debt` / `kernel_certificate` 派生，不接受 Agent 写入。
- **端点与引用**：`declaration` → `SemanticEntity(declaration)`；`method_pattern` → `SemanticEntity(method_pattern)`；`expansion_refs` → `ProofTransition | Inference | Transport | Evidence`；`evidence_refs` → `Evidence`。
- **读回与重开**：`graph.get`、`graph.neighborhood`（`implements_method`、`expands_to`、`invoked_by`、`defined_by_declaration`）、`workspace.search(kinds=["macro"])`。
- **负责人结论**：`已裁决·按推荐（待实现与 E5 核销）`。

<details>
<summary>E4.3 候选 JSON：有效请求 / 失败请求（<code>macro</code>）</summary>

有效请求（一阶常系数线性递推的母函数宏，指向具体 `Transport` 与 `Inference` 展开）：

```json
{
  "local_ref": "x.ogf_order1",
  "kind": "macro",
  "op": "create",
  "payload": {
    "label": "一阶常系数递推母函数求解宏",
    "extension_kind": "bridge",
    "parameters": [
      { "name": "c", "type": "ℚ", "role": "parameter" },
      { "name": "r", "type": "ℚ", "role": "parameter" }
    ],
    "contract": {
      "text": "若 $a_0 = c$ 且 $\\forall n,\\ a_{n+1} = r a_n$，则 $A(x) = \\frac{c}{1 - rx} \\in \\mathbb{Q}[[x]]$ 且 $a_n = c r^n$。"
    },
    "method_pattern": "$new:e.method.ogf_linrec",
    "expansion_refs": [
      { "kind": "transport", "id": "$new:t.seq_to_fps" },
      { "kind": "proof_transition", "id": "$new:tr.solve_1_minus_2x" }
    ],
    "scope": "theory",
    "value_notes": {
      "compression_note": "把编码、移位求和、形式求逆与系数提取 4 步折成 1 步调用",
      "transfer_note": "适用于任意 (c, r) ∈ Q^2 的一阶齐次线性递推",
      "pedagogical_note": "初学者可随时点击展开回看 4 步与形式逆元条件"
    }
  }
}
```

失败请求（无展开步骤且无信任边界说明；预期诊断 `unexpandable_macro`）：

```json
{
  "local_ref": "x.bad_empty",
  "kind": "macro",
  "op": "create",
  "payload": {
    "label": "黑盒宏",
    "extension_kind": "schema",
    "parameters": [],
    "contract": { "text": "任意递推直接出答案" },
    "expansion_refs": [],
    "scope": "global"
  }
}
```

</details>

#### E4.4 条件、引理与失败见证（复用既有种类，不新增第 33 个 `EntityKind`）

- **引理**：直接复用 `SemanticEntity(semantic_kind="declaration", declaration_kind="lemma")`。若仅限某一条证明内部使用的临时引理，以 `uses_entities` 关联并在需要复用到多条证明时提升为 `Macro(extension_kind="propositional")`。
- **局部守卫与排除**：沿用 `GuardSpec` / `GuardPartition` / `ExclusionSpec`（[semantic-write-contract.md §S14.1](../semantic-write-contract.md)），在 E1/E3/E4 扩展到 `method_pattern`、`theory_adapter`、`transport`，并为 `ExclusionSpec` 增加可选 `evidence_refs`（使其能指向 `Evidence(counterexample)`）。
- **失败见证与缺证分离**：
  - **局部缺证（不是命题错误）**：创建 `Debt`（如 `proof_debt` / `assumption_debt`），`attached_to` 精确指向该条 `ProofTransition`、`Inference`、`Transport` 或 `TheoryAdapter`，`failure_mode` 评估新增 `step | branch | transport`（或在 `route` 下由 `attached_to` 精确锚定）。
  - **局部反例（不推广到整条路线）**：创建 `Evidence(evidence_kind="counterexample")`，通过 `refutation_scope`（`step | branch | transport_direction | adapter | statement`）与 `supports`（指向具体被否定的对象）限定杀伤半径。

---

### 3.6 12 类系统签发对象 + 4 类非枚举权威记录

全部标记为 `系统签发`。`propose_changes` 收到以这些 `EntityKind` 为 `kind` 的 `create/edit/retire` 时必须以 `forbidden_system_kind` 拒绝。Agent 的唯一职责是**精确引用其 `StableId` 并在发现缺失/损坏时挂出提案诊断或 `Debt`**。

| `EntityKind` | 唯一签发源 | 是否为待补建模核心节点 | Agent 允许的引用方式与缺失报告方式 |
| --- | --- | --- | --- |
| `SourceWork` | 材料导入/书目登记流程 | 否 | 只读引用；缺失书目时保持未解析并在提案说明中提示 |
| `SourceEdition` | 材料导入/版本绑定流程 | 否 | 只读引用；版本未解析不阻断登记（见 [数据模型](../data-model.md)） |
| `SourceArtifact` | Artifact Pool / Ink 快照保存 / 冻结流程 | 否 | 在 `source_span.artifact_id` 中引用；禁止伪造哈希 |
| `IngestionRequest` | 摄取调度服务 / 取材登记 | 否 | 只读审计引用；取材走 `curation.request` |
| `IngestionResult` | 摄取执行器 | 否 | 只读审计引用 |
| `ConversionRun` | PDF→Markdown 转换管线（Marker 等） | 否 | 只读审计引用；怀疑 OCR 错误走 errata 或 `parse_debt` |
| `DocumentIndex` | 索引抽取器（带版本） | 否 | 只读导航；缺失时不得宣称完成索引闭包 |
| `RegionCandidate` | 粗扫/区域切分管线 | 否 | 只读候选；确认边界后仍须以 `source_span` 登记 |
| `MapBuildUnit` | 深度建图工作包规划器 | 否 | 只读范围约束（focus/context/guard） |
| `BoundaryIssue` | 边界完整性检查器 | 否 | 只读引用；可提示用户先修边界再扩图 |
| `ParseIssue` | 解析/OCR 检查器 | 否 | 只读引用；Agent 报告新发现的解析问题应提 `Debt(parse_debt)` |
| `QualityReport` | 质量评估管线 | 否 | 只读引用 |

**4 类非 `EntityKind` 权威记录（同属 `系统签发`）**：

- **`FormalArtifact`（含 `lean.check` 校验回执）**：仅由 `lean.check` 或本地 mathlib 校验服务签发；Agent 只能在 `Evidence(typecheck | kernel_certificate)` 中按回执 ID 引用。
- **计算与交互回执（`SageProbeReceipt`、`MathSceneArtifact`、`SketchArtifact`）**：分别由 `sage.probe`、`scene.propose`、`sketch.propose` 持久化签发（`mathscape:sage-receipt/...`、`mathscape:scene/...`、`mathscape:sketch/...`）；`math_scene` 与 `sketch` 仅作示意/教学，**绝不**充当证明或精确计算证书。
- **`TrustRecord`**：7 轴（`provenance / parse / segmentation / typing / proof / alignment / curation`）均由服务端计算写入；任何含 `trust` 键的提案直接报 `forbidden_trust_claim`。
- **人工决定**：`SetAlignmentReview`、`SetRepresentationBindingReview`、`SetDebtSettlement`、提案逐条接受/拒绝/拆分、用户自评演绎回执均只能由用户显式动作产生（[map_edit.rs](../../crates/mathscape-domain/src/map_edit.rs) 的 `is_user_only()`）。

> **反向例**：`{ "local_ref": "bad.art", "kind": "source_artifact", "op": "create", "payload": { "sha256": "..." } }` → 预期诊断 `forbidden_system_kind`（“系统签发对象禁止经 `propose_changes` 创建或修改”）。

---

## 4. 核心对照：`T`（运输）独立记录 vs 证明步骤派生（`E-D1`）

使用 [路线图](../roadmap.md) 与 §6 约定的标准案例：**$a_0 = 1,\ a_{n+1} = 2a_n$**。  
假设工作区已存在两个既有表示核：

- `R_seq` = `mathscape:representation-core/1000...`（自然数下标数列 $\mathbb{N} \to \mathbb{Q}$）
- `R_fps` = `mathscape:representation-core/2000...`（形式幂级数环 $\mathbb{Q}[[x]]$）
- `R_eval` = `mathscape:representation-core/3000...`（实点态收敛级数求值视图）

且本案需要同时表达 **4 件事**：

1. 正向编码 $T_{\text{seq}\to\text{fps}}$：数列 $(a_n) \mapsto A(x) = \sum_{n\ge 0} a_n x^n$，含回程 $[x^n]A(x) = a_n$（`equivalence`）；
2. 在 `R_fps` 内把递推推成 $(1-2x)A(x) = 1$ 并求形式逆 $A(x) = \sum 2^n x^n$，再经回程提取 $a_n = 2^n$；
3. 从 `R_fps` 到 `R_eval` 的**带条件**运输 $T_{\text{fps}\to\text{eval}}$：仅在 $|x| < R_{\text{conv}}$（此处 $|x| < 1/2$）内成立（`goal_reduction`，丢失任意点可代值性）；
4. **用户/审核动作**：拒绝“可在 $x = 1$ 处代值求和得 $-1$”，**同时完整保留第 1–2 步的形式推导**。

### 4.1 维度对照表

| 评估维度 | 方案 A：独立 `transport` 记录（**推荐**） | 方案 B：由 `ProofTransition` 派生视图 |
| --- | --- | --- |
| **单独引用与 R3 回执挂载** | 天然拥有 `StableId`（`mathscape:transport/<64-hex>`）；读者可直接写“我已理解 `R_seq ↔ R_fps` 的系数回程”或质疑 `T_fps→eval` | 只能引用某道题里的一次具体 `ProofTransition` 或脆弱的派生查询键；原步骤重构后引用易漂移 |
| **跨题复用** | 解 Fibonacci 时直接复用同一条 `t.seq_to_fps`，只新建新的 `witness_transitions` | 每道题各有一串 `ProofTransition`，跨题聚合只能靠字符串/启发式匹配，极易误并或漏并 |
| **单向反转拦截** | 单条记录即包含 `transport_tier`、`reverse_map`、`preconditions` 与 `lost_information`，规划期 $O(1)$ 拦截无证书反转 | 必须遍历多条零散步骤并猜测“哪一步是哪一步的逆”，难以给出确定性诊断 |
| **局部拒绝（拒 `x=1`，留形式推导）** | 在同一提案中直接**拒绝 `t.fps_to_eval_x1`（或接受带排除项的 `t.fps_to_eval` + 反例 `ev.x_eq_1`）**，切片 4 拆出剩余项；`t.seq_to_fps` 与形式推导零受损 | `ProofTransition` 链耦合在同一证明骨架中，拒掉单步后易触发下游依赖级联阻断，且难以把“允许 $|x|<1/2$ 但拒 $x=1$”沉淀为可复用边界 |
| **主地图可视化** | 直接投影为 `R_seq ⇄ R_fps → R_eval` 的结构骨架，一眼看清哪里有双程、哪里有收敛鸿沟 | 默认藏在折叠的证明步骤里，需要额外物化管道才能在表示核之间画边 |
| **与既有契约一致性** | 与 `Alignment`、`RepresentationBinding`（`PayloadShape::Entity` + 投影为边）完全同构 | 与当前所有一等语义边设计不一致，需引入“派生边可挂账”的特殊机制 |
| **代价与风险** | 多 1 个 `EntityKind` 与约 20 处触点；需防止 Agent 为一次性巧合建过度泛化的 `T` | 少 1 个 `EntityKind`；但会迫使 `ProofTransition` 膨胀出 `reverse_map`/`lost_information` 等非步骤字段 |

### 4.2 方案 A 完整请求草案（独立 `transport` 记录）

下面是一份精简后的完整 `propose_changes` 草案（省略已建好的 `R_seq`/`R_fps`/`R_eval` 创建条目以及同提案内供 `witness_transitions` 回指的 `tr.encode_pow2` / `tr.extract_pow2` 两条 `proof_transition` 条目，直接展示核心对象）：

```json
{
  "request_id": "e0-demo/pow2-option-a",
  "rationale": "以独立 Transport 记录表达 a_0=1, a_{n+1}=2a_n 的数列<->形式幂级数双程运输，以及形式幂级数->实数求值的条件单向运输，并将 x=1 反例精确挂在求值运输上。",
  "target_object": "t.seq_to_fps",
  "serves": "exploration",
  "proposed_objects": [
    {
      "local_ref": "t.seq_to_fps",
      "kind": "transport",
      "op": "create",
      "payload": {
        "label": "普通母函数编码与系数提取回程",
        "source_representation": "mathscape:representation-core/1000000000000000000000000000000000000000000000000000000000000000",
        "target_representation": "mathscape:representation-core/2000000000000000000000000000000000000000000000000000000000000000",
        "transport_tier": "equivalence",
        "forward_map": { "text": "$(a_n)_{n\\ge 0} \\mapsto A(x) = \\sum_{n\\ge 0} a_n x^n \\in \\mathbb{Q}[[x]]$" },
        "reverse_map": { "text": "$A(x) \\mapsto a_n = [x^n]A(x)$（对一切 $n \\in \\mathbb{N}$）" },
        "preconditions": [
          { "guard_id": "same_ring", "predicate": { "text": "数列系数与形式幂级数系数取自同一交换环（此处为 $\\mathbb{Q}$）" } }
        ],
        "preserved_invariants": ["逐项线性组合", "逐项相等 <-> 形式幂级数相等"],
        "lost_information": [],
        "exclusions": [],
        "witness_transitions": ["$new:tr.encode_pow2", "$new:tr.extract_pow2"]
      }
    },
    {
      "local_ref": "t.fps_to_eval_x1",
      "kind": "transport",
      "op": "create",
      "payload": {
        "label": "将 1/(1-2x) 解释为点态实级数求和（仅 |x| < 1/2 有效）",
        "source_representation": "mathscape:representation-core/2000000000000000000000000000000000000000000000000000000000000000",
        "target_representation": "mathscape:representation-core/3000000000000000000000000000000000000000000000000000000000000000",
        "transport_tier": "goal_reduction",
        "forward_map": { "text": "在满足 $|x| < 1/2$ 的实数点处令 $A(x)$ 取绝对收敛和 $1/(1-2x)$" },
        "reverse_map": null,
        "preconditions": [
          { "guard_id": "radius_half", "predicate": { "text": "$|x| < 1/2$（比值判别给出的收敛半径）" } }
        ],
        "preserved_invariants": ["收敛区间内的四则代数恒等式"],
        "lost_information": [
          {
            "short": "收敛半径外无法代值",
            "claim": "形式恒等式 (1-2x)A(x)=1 对 x=1 不推出 sum 2^n = -1",
            "direction": "source_has_target_lacks"
          }
        ],
        "exclusions": [
          {
            "case": { "text": "在 $x = 1$ 处直接代入 $\\sum_{n\\ge 0} 2^n = \\frac{1}{1-2} = -1$" },
            "kind": "diverges",
            "reason": "违背守卫 |x| < 1/2；部分和 2^{N+1}-1 发散至 +infty",
            "evidence_refs": ["$new:ev.x_eq_1"]
          }
        ]
      }
    },
    {
      "local_ref": "debt.conv_radius",
      "kind": "debt",
      "op": "create",
      "payload": {
        "debt_kind": "proof_debt",
        "attached_to": "$new:t.fps_to_eval_x1",
        "status": "open",
        "obligation": "证明 $\\sum_{n\\ge 0} 2^n x^n$ 在 $|x| < 1/2$ 上绝对收敛于 $\\frac{1}{1-2x}$",
        "quantifier": "∀ x ∈ ℝ, |x| < 1/2",
        "failure_mode": "route",
        "failure_note": "未还清前仅能使用形式幂级数结论 a_n = 2^n，不得做实数代值求和。"
      }
    },
    {
      "local_ref": "ev.x_eq_1",
      "kind": "evidence",
      "op": "create",
      "payload": {
        "evidence_kind": "counterexample",
        "supports": ["$new:t.fps_to_eval_x1"],
        "refutation_scope": "transport_direction",
        "witness_summary": {
          "assignment": { "x": "1" },
          "expected_if_valid": "-1",
          "actual": "部分和 2^{N+1} - 1 -> +infty"
        },
        "source_spans": [],
        "receipt_refs": [
          {
            "kind": "sage_receipt",
            "id": "mathscape:sage-receipt/dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd"
          }
        ],
        "caveats": ["仅否定在 x=1 处代值，不否定形式推导 (1-2x)A(x)=1 与 a_n=2^n。"]
      }
    }
  ]
}
```

*方案 A 下的失败用例（若试图声称 `t.fps_to_eval_x1` 为 `equivalence` 却缺少 `reverse_map`，或将 `source_representation` 与 `target_representation` 设成同一个 `R`）*：

```json
{
  "local_ref": "t.bad_equiv",
  "kind": "transport",
  "op": "create",
  "payload": {
    "label": "非法等价运输",
    "source_representation": "mathscape:representation-core/2000000000000000000000000000000000000000000000000000000000000000",
    "target_representation": "mathscape:representation-core/2000000000000000000000000000000000000000000000000000000000000000",
    "transport_tier": "equivalence",
    "forward_map": { "text": "$A(x) \\mapsto A(x)$" },
    "reverse_map": null
  }
}
```

> 预期诊断：`same_representation_transport`、`missing_reverse_map`。若审核时用户选择**拒绝** `t.fps_to_eval_x1`，仅需连带处理依赖它的 `debt.conv_radius` 与 `ev.x_eq_1`；`t.seq_to_fps` 及其形式推导仍作为独立闭合子集被接受。

### 4.3 方案 B 对照草案（仅由 `ProofTransition` 派生）

如果不设独立 `transport`，调用者只能把“跨表示跳步”与“回程”塞进两条 `ProofTransition` 的 `derived_transport_hint`（同提案前置 `st.*` 省略），且 `R_fps → R_eval` 必须绑定到某一道题的 `ProofState` 上才能存在：

```json
{
  "request_id": "e0-demo/pow2-option-b",
  "rationale": "对照组：不引入独立 transport，用带表示切换标记的 proof_transition 派生运输视图。",
  "proposed_objects": [
    {
      "local_ref": "tr.encode_pow2",
      "kind": "proof_transition",
      "op": "create",
      "payload": {
        "transition_kind": "transport_step",
        "input_states": ["$new:st.seq_pow2"],
        "output_states": ["$new:st.fps_pow2"],
        "operator_label": "OGF 编码：a_n -> sum a_n x^n",
        "derived_transport_hint": {
          "direction": "forward",
          "pair_with": "$new:tr.extract_pow2",
          "tier": "equivalence"
        }
      }
    },
    {
      "local_ref": "tr.extract_pow2",
      "kind": "proof_transition",
      "op": "create",
      "payload": {
        "transition_kind": "transport_step",
        "input_states": ["$new:st.fps_solved"],
        "output_states": ["$new:st.seq_closed"],
        "operator_label": "提取系数：[x^n]A(x) = a_n",
        "derived_transport_hint": {
          "direction": "reverse",
          "pair_with": "$new:tr.encode_pow2",
          "tier": "equivalence"
        }
      }
    },
    {
      "local_ref": "tr.eval_x1",
      "kind": "proof_transition",
      "op": "create",
      "payload": {
        "transition_kind": "transport_step",
        "input_states": ["$new:st.fps_solved"],
        "output_states": ["$new:st.eval_x1"],
        "operator_label": "在 x=1 代值求值（依赖本案状态）"
      }
    }
  ]
}
```

**方案 B 暴露的三个结构短板**：

1. `tr.encode_pow2` 与 `tr.extract_pow2` 的 `pair_with` 是**相互循环引用**，且它们连接的分别是 `(st.seq_pow2, st.fps_pow2)` 与 `(st.fps_solved, st.seq_closed)`——这两步本质上是**同一抽象运输契约的两次实例调用**，强行从步骤派生无法给出唯一的 `StableId`；
2. 解第二道递推（Fibonacci）时，系统不知道如何引用 `OGF 编码 ↔ 系数提取` 而不依赖第一道题的 `st.seq_pow2`；
3. 当用户想说“我拒绝在 $x=1$ 代值，但保留 $|x|<1/2$ 的求值规则”时，方案 B 必须伪造一个“永远不会被使用的虚拟 `ProofState`”来挂 `Debt` 与 `exclusions`。

> **E0 建议结论**：采纳 **方案 A（独立 `transport` 条目 + 可选 `witness_transitions`）**。同时允许对**尚未提炼成可复用契约的偶发跨表示跳步**先仅写 `ProofTransition(transition_kind="transport_step")`，待确认有复用价值后再由用户/Agent 升格为 `transport`，兼顾轻量探索与严谨复用。

---

## 5. 分支证明完整样例：$ax = b$（`a = 0` vs `a != 0`）

本例验证 **E2 + E4** 的协作边界：局部上下文隔离、多输出分情况过渡、多前提 AND 推理、只在 `a != 0` 分支允许除法、兄弟分支偷用假设拦截，以及“缺证书（允许暂存，`proof = none`）”与“结构非法（直接阻断）”的分离。

### 5.1 合法双分支骨架（精简片段）

```json
{
  "request_id": "e0-demo/ax-eq-b-branches",
  "rationale": "在域 F 中对 ax = b 按 a = 0 与 a != 0 分情况；仅在 a != 0 分支允许除以 a。",
  "target_object": "inf.ax_b_join",
  "serves": "exploration",
  "proposed_objects": [
    {
      "local_ref": "ctx.root",
      "kind": "proof_context",
      "op": "create",
      "payload": {
        "parent_context": null,
        "dialect_scope": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
        "branch_label": "root",
        "introduced_locals": [
          { "name": "a", "type": "ℝ", "role": "parameter" },
          { "name": "b", "type": "ℝ", "role": "parameter" },
          { "name": "x", "type": "ℝ", "role": "universal" }
        ],
        "introduced_assumptions": [],
        "discharged_assumptions": []
      }
    },
    {
      "local_ref": "ctx.zero",
      "kind": "proof_context",
      "op": "create",
      "payload": {
        "parent_context": "$new:ctx.root",
        "dialect_scope": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
        "branch_label": "a = 0",
        "introduced_locals": [],
        "introduced_assumptions": [
          {
            "assumption_id": "a_eq_0",
            "surface_statement": { "text": "$a = 0$" },
            "explicitness": "explicit"
          }
        ],
        "discharged_assumptions": []
      }
    },
    {
      "local_ref": "ctx.nonzero",
      "kind": "proof_context",
      "op": "create",
      "payload": {
        "parent_context": "$new:ctx.root",
        "dialect_scope": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
        "branch_label": "a != 0",
        "introduced_locals": [],
        "introduced_assumptions": [
          {
            "assumption_id": "a_ne_0",
            "surface_statement": { "text": "$a \\neq 0$" },
            "explicitness": "explicit"
          }
        ],
        "discharged_assumptions": []
      }
    },
    {
      "local_ref": "expr.goal_root",
      "kind": "expression_candidate",
      "op": "create",
      "payload": {
        "surface_latex": "ax = b \\iff \\text{解集刻画}",
        "dialect_scope": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
        "proof_context": "$new:ctx.root",
        "candidate_status": "disambiguated"
      }
    },
    {
      "local_ref": "expr.goal_zero",
      "kind": "expression_candidate",
      "op": "create",
      "payload": {
        "surface_latex": "0 = b \\iff (b = 0 \\Rightarrow \\forall x) \\land (b \\neq 0 \\Rightarrow \\varnothing)",
        "dialect_scope": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
        "proof_context": "$new:ctx.zero",
        "candidate_status": "disambiguated"
      }
    },
    {
      "local_ref": "expr.goal_nonzero",
      "kind": "expression_candidate",
      "op": "create",
      "payload": {
        "surface_latex": "x = b / a",
        "dialect_scope": "mathscape:dialect-scope/4444444444444444444444444444444444444444444444444444444444444444",
        "proof_context": "$new:ctx.nonzero",
        "candidate_status": "disambiguated"
      }
    },
    {
      "local_ref": "st.root",
      "kind": "proof_state",
      "op": "create",
      "payload": { "context": "$new:ctx.root", "state_kind": "open", "goals": ["$new:expr.goal_root"] }
    },
    {
      "local_ref": "st.zero",
      "kind": "proof_state",
      "op": "create",
      "payload": { "context": "$new:ctx.zero", "state_kind": "open", "goals": ["$new:expr.goal_zero"] }
    },
    {
      "local_ref": "st.nonzero_in",
      "kind": "proof_state",
      "op": "create",
      "payload": { "context": "$new:ctx.nonzero", "state_kind": "open", "goals": ["$new:expr.goal_root"] }
    },
    {
      "local_ref": "st.nonzero_out",
      "kind": "proof_state",
      "op": "create",
      "payload": { "context": "$new:ctx.nonzero", "state_kind": "open", "goals": ["$new:expr.goal_nonzero"] }
    },
    {
      "local_ref": "tr.split_a",
      "kind": "proof_transition",
      "op": "create",
      "payload": {
        "transition_kind": "case_split",
        "input_states": ["$new:st.root"],
        "output_states": ["$new:st.zero", "$new:st.nonzero_in"],
        "operator_label": "按 a = 0 / a != 0 分情况"
      }
    },
    {
      "local_ref": "tr.div_a",
      "kind": "proof_transition",
      "op": "create",
      "payload": {
        "transition_kind": "apply",
        "input_states": ["$new:st.nonzero_in"],
        "output_states": ["$new:st.nonzero_out"],
        "operator_label": "同除以 a（使用 a_ne_0）",
        "used_assumptions": [
          { "proof_context": "$new:ctx.nonzero", "assumption_id": "a_ne_0" }
        ]
      }
    },
    {
      "local_ref": "inf.ax_b_join",
      "kind": "inference",
      "op": "create",
      "payload": {
        "representation": "mathscape:representation-core/6666666666666666666666666666666666666666666666666666666666666666",
        "conclusion": "$new:st.root",
        "premises": ["$new:st.zero", "$new:st.nonzero_in"],
        "aggregation": "AND",
        "level": "tactic_level",
        "operator_label": "分情况汇合",
        "witness_transition": "$new:tr.split_a"
      }
    }
  ]
}
```

### 5.2 两类失败形态的明确区分

| 场景 | 是否阻断 `propose_changes` | 诊断/状态呈现 |
| --- | --- | --- |
| **结构非法**：在 `st.zero`（`ctx.zero`）下提交 `tr.bad_div`，引用 `ctx.nonzero#asm/a_ne_0` | **是（`blocked`）** | `error: assumption_out_of_scope`（精确指向 `local_ref = tr.bad_div` 与非法假设引用） |
| **遗漏条件但结构合法**：在 `st.root` 下直接写 `tr.naive_div`（`operator_label = "两边同除以 a"`，`used_assumptions = []`） | **否（允许暂存）** | 审核页/Agent 或用户将 `Debt(assumption_debt, obligation="需保证 a != 0")` 精确挂到 `attached_to = tr.naive_div`；不把整条命题标错 |
| **缺形式证书**：上述 `tr.div_a` 与 `inf.ax_b_join` 均未附 `lean_receipt` | **否（允许暂存）** | `TrustRecord.proof = none`，`Inference.certification_status = candidate`；UI 明确标示“未形式校验”，与 `error` 视觉分离 |

---

<a id="coverage-tests"></a>
## 6. 工程影响面、测试与 E1–E4 串行落地

### 6.1 数据库与共享触点盘点

- **SQLite 迁移**：[0005_source_map.sql](../../migrations/0005_source_map.sql) 的 `map_objects.entity_kind` 为无 `CHECK` 约束的 `TEXT NOT NULL`，[map_edit.rs](../../crates/mathscape-store-sqlite/src/map_edit.rs) 直接写入序列化名称，因此 **新增全部 `EntityKind` 载荷不需要修改 `map_objects` 表结构**（零 migration 冲突）。仅当 E2 需要按 `effective_context_hash` 做数据库级索引去重时，再协商追加一次纯索引迁移。
- **共享契约与工具版本**：每合并一个切片（E1 / E2 / E3 / E4），必须同步更新 [semantic-write-contract.md](../semantic-write-contract.md)、`TOOL_SCHEMA_VERSION`（当前 `mathscape-mcp/29`）与 `tool_table_fingerprint_is_pinned` 固定指纹，以及 `skills/mathscape-worknet/SKILL.md` 的 `tool_schema_version` 与对应参考文档（遵循 R0 规则：串行合入 `main`）。
- **新增可写语义种类的固定触点清单**（以当前 `RepresentationBinding` 在仓库中的 25 处引用为参照）：
  - **Domain**：`crates/mathscape-domain/src/{entity,map_edit}.rs`、`crates/mathscape-domain/src/semantic/{mod,changes,display}.rs`（顺手修复 `MapEditPayload::entity_kind()` 的静默 `.unwrap_or`）。
  - **Orchestrator**：`crates/mathscape-orchestrator/src/{map_edit,semantic_plan,semantic_view,source_integrity,review_atoms}.rs`。
  - **Store / Query**：`crates/mathscape-store-sqlite/src/map_edit.rs`、`crates/mathscape-query/src/{semantic_graph,source_graph}.rs`、`crates/mathscape-query/src/search/providers.rs`。
  - **MCP**：`crates/mathscape-mcp/src/tools/{mod,propose,graph,search}.rs`、`crates/mathscape-mcp/src/tools/propose/semantic.rs`、`crates/mathscape-mcp/tests/mcp.rs`。
  - **Desktop / Frontend**：`apps/mathscape-desktop/src/{change_sets,change_set_anchors}.rs`、`frontend/src/graph/{cytoscape,graph-controller,taxonomy}.ts`、`frontend/src/semantic/{detail,labels}.ts`（以及 `review/` 标签与 diff）、`frontend/tests/unit/semantic-layer.spec.ts`。

### 6.2 串行落地顺序

1. **E1**（已合入 PR #125）：`mathematical_object`、`proof`（`outline_only` 态）、`method_pattern`（含双实例升格、`trigger_cues` 与 `ExclusionSpec`）。
2. **E2**（已合入 PR #127）：`proof_context`（含 `LocalAssumption` 与 `effective_context_hash`）、`proof_state`、`proof_transition`（含兄弟分支假设拦截与 `instantiations`）、`expression_candidate` + `Debt.attached_to` 扩展到证明局部 + `proof` 挂接 `root_state`/`transition_refs`。
3. **E3**（已合入 PR #129）：`DialectScope.parent_scope`（判环）与 `local_symbols[].symbol_id`、`source_unit.local_references`、`evidence`（接入 `sage_receipt` / `lean_receipt` 签发校验与 `broken_guards`）、`operational_profile`、`theory_adapter`、`Alignment` 源端扩展与 `adapter`/`target_guards`/`evidence_refs`、`RepresentationBinding.symbol_map[].symbol_id`。
4. **E4**（已合入 PR #133）：`inference`、`transport`（方案 A）、`macro`（含防环、`trigger_cues` 与 `ExtensionEvent` 派生）、`Debt` 全端点与 `FailureMode` 扩展、`method_pattern.macro_refs`、以及 `RepresentationCore` 编辑白名单收紧（`carrier`/`binders` 归入身份字段）。
5. **E5**（已完成，见 **§7**）：修复 E1–E4 × R4 两处跨层交互缺陷，落地 32/32 `EntityKind` 全量端到端验证矩阵（§4 往返路线、§5 分支隔离、12 类系统签发阻断、治理与旧库兼容）并完成全量回归。

### 6.3 E5 验收测试矩阵

- **旧数据回归**：重放 [Fibonacci 双教材](../../fixtures/emir/fibonacci-two-books/)（6 个 change set、53 对象，涵盖 `theory/concept/declaration/problem_schema` 与 `alignment/debt`）和 [母函数双教材](../../fixtures/emir/generating-functions-two-books/)（6 个 change set、35 对象，涵盖 `representation_core/binding`），核对旧载荷、跨书编号、表示绑定与既有 `beyond_current_contract` 注释状态。入口见 [change_sets.rs](../../apps/mathscape-desktop/src/change_sets.rs)（`emir_fixture_accepts_and_learning_view_marks_seen_material`、`stage2_generating_functions_fixture_accepts_projects_and_guards_retire`）。
- **新路线（§4）**：以 $a_0=1,\ a_{n+1}=2a_n$ 实跑数列、形式级数、递推到 $(1-2x)A=1$ 的推导、系数回程、收敛条件与 `x=1` 例外；断言 R4 直接编辑 `t.seq_to_fps` 后拒绝 `t.fps_to_eval_x1`（级联其 `debt` 与 Sage 支撑反例）仍保留形式推导；补充第二个独立实例后验证 `method_pattern` 从 `candidate_single_instance` 升格为 `promoted_multi_instance`，以及 R3 对象级回执与透镜一致。入口见 [e5_matrix_tests.rs](../../apps/mathscape-desktop/src/e5_matrix_tests.rs)（`e5_pow2_roundtrip_transport_method_promotion_partial_reject_r3_r4_and_reopen`）。
- **分支（§5）**：以 $ax=b$ 的 $a=0$ 与 $a \neq 0$ 路线实跑局部上下文、状态、表达式与多前提 `Inference`；断言兄弟分支偷用 `a_ne_0` 被 `assumption_out_of_scope` 阻断、缺条件挂账与缺证书（`trust.proof = none`、`certification_status = candidate`）及结构非法三者分开呈现，且 `heuristic` 折叠证明局部、`proof_local` 展开。入口见 [e5_matrix_tests.rs](../../apps/mathscape-desktop/src/e5_matrix_tests.rs)（`e5_ax_eq_b_branching_proof_isolation_and_certificate_separation`）。
- **一致性、系统边界与治理**：12 类系统签发 `EntityKind` 逐一触发 `forbidden_system_kind`、`LocalReference` 未解析不投影 `cites`、同一 `request_id` 幂等重放与篡改冲突、旧 `base_commit` 并发 OCC 冲突、跨 `$new:<ref>#sym/...` 片段引用的部分接受拆分与 R4 再编辑、D18 `overrides_user_amendment` 软告警、以及旧库 pre-R4 决策与 `NULL` 回执兼容打开。入口见 [e5_matrix_tests.rs](../../apps/mathscape-desktop/src/e5_matrix_tests.rs)（`e5_all_12_system_kinds_rejected_and_local_references_verified`、`e5_governance_idempotency_occ_split_amend_d18_and_legacy_open`）。

---

## 7. E5 实跑验收与 32 类覆盖核销记录（2026-12-20）

### 7.1 E5 跨层审计发现并修复的 2 处真实缺陷

在将 E1–E4 领域对象与 R4 暂存直接编辑 / 部分拆分联调时，E5 审计定位并修复了两处仅在跨层交互时暴露的真实缺陷（均已补齐单测与集成测试）：

1. **E1 共享子类嵌套白名单与 D18 字段名归一化遗漏**（[review_atoms.rs](../../crates/mathscape-orchestrator/src/review_atoms.rs)）：此前用户在审核页直接修订暂存中的 `semantic_entity(mathematical_object / proof / method_pattern)` 嵌套字段（如 `mathematical_object.uses_entities`、`mathematical_object.exclusions`、`proof.uses_entities`、`method_pattern.exclusions`、`method_pattern.uses_entities`）时，会被误判为修改身份字段，且 `normalize_edit_field_name` 未剥离 `mathematical_object.` 前缀导致 D18 `overrides_user_amendment` 对不齐。现已补齐白名单与归一化映射。
2. **E3 片段引用（`$new:<ref>#sym/...`、`#asm/...`、`#ref/...`）的依赖追踪与拆分改写遗漏**（[review_atoms.rs](../../crates/mathscape-orchestrator/src/review_atoms.rs)、[proposal-model.ts](../../frontend/src/review/proposal-model.ts)）：此前部分接受/拒绝拆分提案时，形如 `"$new:ds.1#sym/sym_a"` 的片段引用未被识别为对 `ds.1` 的依赖，且系统拆分后无法改写为 `"<stable_id>#sym/sym_a"`，同时跨提案已接受对象的 `<stable_id>#sym/...` 依赖也未剥离片段后缀。现已前后端对称修复并验证通过（`e5_fragment_refs_track_dependencies_rewrite_on_split_and_classify_e1_subclasses`、`e5_governance_idempotency_occ_split_amend_d18_and_legacy_open`、以及 [review-proposals.spec.ts](../../frontend/tests/unit/review-proposals.spec.ts)）。

### 7.2 32 类 `EntityKind` 全量实跑核销表（32 / 32 无遗漏）

所有读回断言均在**重新打开 fresh `McpWorkspace` / `DesktopService` / `SqliteArtifactStore`** 之后执行，满足 §1 第 1–4 条全部判定标准：

| 分类 | `EntityKind`（共 32） | 写入边界 | 正向 / 修订 / 派生 / 读回验证 | 反向 / 隔离验证 | 实跑证据 |
| --- | --- | --- | --- | --- | --- |
| **基线 9 类** | `SourceSpan` | 独立条目（只创建） | MD 原文范围校验、作为 `source_unit` / `evidence` / `dialect_scope` 证据 | 跨旧夹具回归 | `e5_all_12_system_kinds_...`、`e5_pow2_...`、`emir_fixture_...` |
| | `SourceSemanticUnit` | 独立条目 + 内嵌 `LocalReference`（`#ref/<id>`） | `create`、`resolved` 与 `unresolved` 引用、重启 `graph.neighborhood` | `unresolved` 带目标触发 `inconsistent_local_reference`；未解析不投影 `cites` | `e5_all_12_system_kinds_...` |
| | `SourceUnitRelation` | 独立条目（`proposed_relations`） | `cites` 关系创建与 `structural` 邻域读回 | 与未解析 `LocalReference` 严格隔离 | `e5_all_12_system_kinds_...`、`emir_fixture_...` |
| | `SemanticEntity` | 独立条目（覆盖全部 7 种 `SemanticKind`：`theory`, `concept`, `declaration`, `problem_schema`, `mathematical_object`, `proof`, `method_pattern`） | `proof` 全三态（`outline_only` → `transition_partial`，带 `root_state` 为 `transition_closed` 且 `trust.proof = none`）；`method_pattern` 单实例告警 → 双实例 `promoted_multi_instance`；`workspace.search(semantic_kind=mathematical_object)` | 单实例 `single_instance_method_pattern`；非法 `instance_refs` 触发 `invalid_reference_kind` | `e5_pow2_...`、`emir_fixture_...` |
| | `DialectScope` | 独立条目（含 `parent_scope` 继承） | 父子作用域链 `ds.ch1` → `ds.note`、部分接受拆分 | 自环 `parent_scope` 触发 `scope_cycle` | `e5_pow2_...`、`e5_governance_...` |
| | `Alignment` | 独立条目（含 `LocalSymbolRef` 源端、`target_guards`、`theory_adapter`、`evidence_refs`） | 局部符号对齐到 `declaration` 守卫（E-H1） | 旧夹具跨书对齐与退化守卫回归 | `e5_pow2_...`、`emir_fixture_...` |
| | `Debt` | 独立条目（`attached_to` 扩展到 `Transport` / `ProofTransition`；`FailureMode` 含 `transport`/`branch`） | 挂到 `t.fps_to_eval_x1`（随 D17 拒收级联清理）与 `tr.naive_div`（`proof_local` 展开可见） | D17 级联阻断孤儿账目 | `e5_pow2_...`、`e5_ax_eq_b_...` |
| | `RepresentationCore` | 独立条目（含 `default_profile`） | `R_seq` / `R_fps` / `R_eval` / `R_real` / `R_other` 建图与邻域投影 | 尝试 `edit` `carrier` 触发 `identity_field_edit` | `e5_pow2_...`、`stage2_generating_functions_...` |
| | `RepresentationBinding` | 独立条目（含 E-H3 `symbol_id`、`theory_adapter`、`operational_profile`、`evidence_refs`） | 绑定方言到表示核及画像/适配器 | 退役守卫与空映射校验 | `e5_pow2_...`、`e5_ax_eq_b_...`、`stage2_generating_functions_...` |
| **E2 4 类** | `ProofContext` | 独立条目（不可变）+ 内嵌 `LocalAssumption`（`#asm/<id>`） | `ctx.root` → `ctx.zero` / `ctx.nonzero` 有效假设 `effective_assumptions` 独立物化 | `edit` 触发 `operation_not_supported`；自环触发 `context_cycle` | `e5_ax_eq_b_...` |
| | `ProofState` | 独立条目（不可变） | `open` / `closed` 状态创建、连接证明 DAG、`trust.proof = none` | `edit` 触发 `operation_not_supported` | `e5_pow2_...`、`e5_ax_eq_b_...` |
| | `ProofTransition` | 独立条目（含 E-H3 `instantiations`、`transport_ref`） | `case_split` 1→2、`apply` 带 `used_assumptions` 与 `instantiations`、`transport_step` 正逆向 | 兄弟分支偷用 `a_ne_0` 触发 `assumption_out_of_scope` | `e5_pow2_...`、`e5_ax_eq_b_...` |
| | `ExpressionCandidate` | 独立条目（含 `#sym/` 片段引用） | 拆分后自动改写 `<ds_id>#sym/sym_a`、R4 直接编辑与 D18 告警 | 写 `trust` 触发 `forbidden_trust_claim`；写 `typechecked` 触发 `forbidden_candidate_status` | `e5_pow2_...`、`e5_ax_eq_b_...`、`e5_governance_...` |
| **E3 4 类** | `LocalSymbol` | 可定位内嵌字段（`DialectScope.local_symbols[]`，键 `<scope>#sym/<symbol_id>`） | 被 `Alignment`、`RepresentationBinding`（E-H3）、`TheoryAdapter` 与 `ExpressionCandidate` 精确引用并在拆分时保真改写 | 跨片段依赖完整性校验 | `e5_pow2_...`、`e5_governance_...` |
| | `TheoryAdapter` | 独立条目 | `ds.ch1` → `e.th.comb` 适配器复用 | 带 `lost_information` 宣称 `bidirectional` 且无 `inverse_guards` 触发 `contradictory_bidirectionality` | `e5_pow2_...` |
| | `Evidence` | 独立条目（桥接引用，系统签发回执） | `source_quote` 与绑定真实落盘 `SageProbeReceipt` 的 `counterexample`（含 E-H1 `broken_guards`） | `human_review` 触发 `forbidden_evidence_kind`；无回执 `computation` 触发 `missing_verified_receipt`；不存在守卫触发 `invalid_guard_ref` | `e5_pow2_...` |
| | `OperationalProfile` | 独立条目 | `L1` / `learner_intro` 挂载到 `RepresentationCore` 与 `RepresentationBinding` | 见 E3 单测非法枚举与类型拦截 | `e5_pow2_...` |
| **E4 3 类** | `Inference` | 独立条目（AND 超边） | 多前提 `AND`、`direction_semantics`（`premises_to_goal` / `goal_to_premises`）、`certification_status = candidate`、`trust.proof = none`、`proof_local` 展开 / `heuristic` 折叠 | 自环触发 `self_cyclic_inference`；跨表示触发 `cross_representation_inference` | `e5_pow2_...`、`e5_ax_eq_b_...` |
| | `Transport` | 独立条目（方案 A） | `equivalence` 双程运输（R4 `user:amend` + Desktop ownership 徽章 + R3 对象级回执与透镜）与 `goal_reduction` 单程运输（D17 拒收级联清理 `Debt`/`Evidence` 且保留形式推导） | 自运输 + 等价缺逆映射触发 `same_representation_transport` + `missing_reverse_map` | `e5_pow2_...` |
| | `Macro` | 独立条目 + 可追溯派生 `ExtensionEvent` | `expansion_refs`、E-H2 `trigger_cues` 命中 `workspace.search`、重启读回 `reuse_sites` 与 `extension_event.derivation = "map_object_revision"` | 空 `expansion_refs` 触发 `unexpandable_macro` | `e5_pow2_...` |
| **系统签发 12 类** | `SourceWork`, `SourceEdition`, `SourceArtifact`, `IngestionRequest`, `IngestionResult`, `ConversionRun`, `DocumentIndex`, `RegionCandidate`, `MapBuildUnit`, `BoundaryIssue`, `ParseIssue`, `QualityReport` | 只读系统签发（禁止 `propose_changes` 伪造） | 系统摄取/索引/诊断链路只读引用 | 逐一调用 `propose_changes` 全部返回 `blocked` + `error: forbidden_system_kind` | `e5_all_12_system_kinds_...` |

### 7.3 既有夹具 `beyond_current_contract` 审计与刻意保留边界

- **旧夹具审计**：
  - [fixtures/emir/fibonacci-two-books/objects.json](../../fixtures/emir/fibonacci-two-books/objects.json) 末尾 4 条早期 `beyond_current_contract` 记录（最初写于 §S4 之前，涉及 `semantic_entity` / `alignment` / `debt` / `dialect_scope`、`plain_label`/`plain_note`/`map_label` 与自动依赖推导）在当前 S4–S18 写契约下已**全部闭环支持**，且 [emir_fixture_accepts_and_learning_view_marks_seen_material](../../apps/mathscape-desktop/src/change_sets.rs) 回归全绿；
  - [fixtures/emir/generating-functions-two-books/](../../fixtures/emir/generating-functions-two-books/) 无任何 `beyond_current_contract` 残留，[stage2_generating_functions_fixture_accepts_projects_and_guards_retire](../../apps/mathscape-desktop/src/change_sets.rs) 回归全绿。
- **按最小兼容原则刻意保留关闭的 2 项来源层细项**（非缺口，按 §0 决定记档）：
  - `DiscoveryUnitKind` 维持 12 种（未暴露 `SourceUnitKind::ProofStep`），因为证明细步现已由 E2 的 `ProofState` + `ProofTransition` 完整结构化承载，避免在来源层与证明局部层形成双轨冗余；
  - `DiscoveryRelationKind` 维持 6 种（未暴露 `states` / `poses`），因为来源陈述与共享声明的映射已由 `Alignment` 承载、`has_part` 由 `parent` 派生。

### 7.4 协议与数据库兼容性核验

- **零新迁移**：数据库维持既有最新迁移 `0035`，未新增任何 SQLite schema 变更；
- **MCP 契约冻结不变**：`TOOL_SCHEMA_VERSION` 维持 `"mathscape-mcp/33"`，`tool_table_fingerprint_is_pinned` 与 `help_lists_every_mcp_tool` 保持全绿；
- **旧库向前兼容**：含 pre-R4 历史 `change_set_decisions`（缺 `object_provenance`/`decision_mode` 或 `receipt_json = NULL`）的工作区重新打开后，`map_object_ownership` 正确回退到 `accepted_as_proposed` / `None`，`review_delta::build_note` 不报错。

> **协作边界**：E 只定义正式数学对象及写读链。共建草图由 C 管，提案决定/回执/透镜由 R3/R4 管。本文件由 E 线维护，[首发路线](../roadmap.md) 与 [任务](../backlog.md) 的状态汇总由路线图维护者更新。
