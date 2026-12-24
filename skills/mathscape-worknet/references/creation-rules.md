> 路径和版本解析见 [`reference-index.md`](reference-index.md)；文中出现的准则名、案例名和工具名都必须先按索引解析。

# 逐类创建、调整与废弃规则

以下“创建”都表示提出草案，实际写入走 `propose_changes` → `staged/blocked` → 用户 `accept/discard`。已开放写入的包括来源层（`source_span`、`source_unit`、`source_relation`）、语义层（`semantic_entity` 含内聚 `guards`/`branches`/`exclusions`、`alignment` 含 `target_branches`、`debt`、`dialect_scope` 含 `local_symbols`）与表示层前半（`representation_core`、`representation_binding`）与证明局部层（`proof_context`、`proof_state`、`proof_transition`、`expression_candidate`）与证据/适配/运行特性层（`evidence`、`operational_profile`、`theory_adapter`，并开放 `dialect_scope.parent_scope`、`local_symbols[].symbol_id`、`source_unit.local_references` 与 `alignment.source` 扩展）以及 R/D/T/X 演绎层（`inference`、`transport`、`macro`，并开放 `proof.inference_refs`、`method_pattern.macro_refs`、`proof_transition.transport_ref` 与 `Debt.FailureMode` `step|branch|transport`；`representation_core.carrier`/`binders` 不可 `edit`）；12 类系统签发对象禁止写入（`forbidden_system_kind`）。任何 `edit` / `retire` 都带 `target_id` 和 `expected_revision`；不要自带正式 id。

## 通用前置

先用 `workspace.search`（查理论、共享对象与表示核时可带 `kinds: ["theory"]` / `["semantic_entity"]` / `["representation_core"]` 和 `scope: "investigation"`）、`graph.get`、必要时 `graph.neighborhood` 和 `material.read` 找到来源与邻域，避免重复建同名对象。所有对象带来源证据、revision、scope 和 rationale（`propose_changes.rationale` 首句必须以 `【来源锚定】`、`【跨书对齐】`、`【表示建模】`、`【题型提炼】`、`【概念/定理升格】`、`【纠错重连】` 或 `【补账/销账】` 开头）。没有 locator 就不能声称已核对原文。遇到跨章节同名编号指代歧义、升格粒度不明或超范围旧边清理时，先调用 `user.ask` 请用户确认并结束本轮，严禁猜测硬连。`proves` 是来源中的证明关系，不是内核证书。

## 来源层

### 来源单元与来源关系

- **什么时候创建**：发现一个能独立解释、引用和回链的定义、定理、证明步骤、方法或问题时创建 `source_unit`；只有来源本身表达了“由……得到/包含/位于”等关系时创建 `source_relation`；缺少原文片段锚点时先用 `material.locate` 取精确范围并创建 `source_span`。
- **前置条件**：已有 Artifact/Span 或可靠 `content_ref`；先查同一材料和 revision。来源对象支持 `create` 与 `edit`；`source_relation` 额外支持 `retire`（放 `proposed_relations` 或 `proposed_objects` 均可），`source_span`（不可变，仅 `create`）与 `source_unit` 不支持 Agent 提议 `retire`。
- **关键字段**：kind、标题/来源标签、source_spans、父单元、关系类型、端点和证据片段；摘要不能替代正文回链。
- **常见错误**：把整章当单元或单个超长 span；把解析修正当原文；把相似文字直接合成一个共享实体；无锚点凭记忆建 span。
- **工具**：已确认 `workspace.search`、`graph.get`、`graph.neighborhood`、`material.read`、`material.locate`、`propose_changes`。

## 对象卡、上下文与守卫

### 对象卡

- **什么时候创建**：开工前，针对目标定理/工具创建一张卡；不是每一个被对齐实体一张。
- **前置条件**：读过对应 object.md 和来源；确认目标的形式结论、全局前提、分支、量词域、排除项和路线标识。
- **关键字段**：object_ref、工具一句话、逐分支结论承诺、全局标量/域/正则性、参数和极限次序、分支 guard、排除项、来源和 revision。
- **常见错误**：把“已有 R”当结论；漏写 B-up 的有限正质量；把对象外路线扩展塞进核心结论；每个实体单独造卡。
- **工具**：当前没有独立的对象卡节点类型；核心精确声明直接建为 `semantic_entity (declaration)`，路线级规划保存在 `propose_changes` 的 `rationale`、`unresolved` 或会话 scratch 中。

### SemanticEntity（含 Theory）与 Alignment

- **什么时候创建**：满足三层升格判别（SKILL.md §4.3）——存在跨教材/手稿对齐、覆盖两题以上或用户指定的通用题型提炼（`problem_schema`），或需要锚定共享概念/精确声明与 mathlib 基线时，先查已有 `theory`（专题书架）与 `semantic_entity`，缺少时建立 `SemanticEntity`，再建立带关系类型、作用域、参数/项下标对照和证据的 `Alignment`；单本书内普通单题直接引用某定理时留在来源层（`source_unit` + `source_relation`），不要为单道常规练习硬造一次性 `problem_schema`；相似措辞本身也不足以合并。
- **理论（`theory`）书架规则**：理论保持扁平（`home_theory: null`），尺度类似课本一章/一个专题（如「线性递推数列」），只回答“这几个概念和定理大概是哪一块儿的”。建前先 `workspace.search`（`kinds: ["theory"]`, `scope: "investigation"`）；新建时填好中英文 `aliases`，不用单个概念名或带 `=`/`$` 的具体算式起名。关于某类对象的定理跟该对象挂同一主书架；日后需重组时，可通过 `edit` 修改非 theory 对象的 `home_theory` 平滑迁移。
- **前置条件**：来源单元已锚定；能区分 `expresses`、`specializes`、`overlaps_with` 等 11 种对齐关系和候选状态；不确定时保留 `retrieved_candidate` / `partially_aligned` / `disputed`，不覆盖已有实体。
- **名称规则**：每个共享对象的 `preferred_labels` 都同时写 `lang` 为 `zh` 和 `en` 的两个名称（不写 `zh-CN` 之类），与材料语言无关；`aliases` 写两种语言的常见叫法。
- **关键字段**：`semantic_kind`（`concept | declaration | theory | problem_schema | mathematical_object | proof | method_pattern`）、`home_theory`、`preferred_labels`、`aliases`、`conventions`、`mathlib_baseline`（`status: "unchecked"`）；对齐线的 `source`、`target`、`relation`、`source_context`、`parameter_map`、`term_index_map`、`lost_information`、`evidence_spans`、`status`；禁止 `same_as`。
- **常见错误**：把两本书的 `SourceSemanticUnit` 直接合并；把 `parameter_map`（第几条命题）说成数列错开；把 Alignment 当 T；自设 `accepted` 或 `trust`；用具体算式给理论起名。
- **工具**：已确认 `propose_changes`（`kind: "semantic_entity" | "alignment"`，支持 `create` / `edit` / `retire`）、`workspace.search`、`graph.get`、`graph.neighborhood`（`edge_types: ["aligns", "in_theory"]`）。

### DialectScope（约定卡与局部符号表）

- **什么时候创建**：来源在某一节范围内固定编号起点（如从第 1 项起编）、符号约定、术语叫法，或需要为后续 `RepresentationBinding` 登记局部符号（如 $a_n$、$A(x)$、$[x^n]$）时创建；锚定在章节 `section` 单元上（`applies_to: "anchor_subtree"`），其下所有子单元自动复用。若本书上层章节已有约定卡，优先用 `parent_scope` 继承，避免重复抄写全书约定。
- **前置条件**：来源范围可定位，`conventions` 至少 1 条且每条带 `evidence_spans`；没有约定卡时对齐线写 `uncontextualized` 并注明原因，不要用空壳约定冒充已解析。
- **关键字段**：`label`、`anchor_unit`、`applies_to`、`parent_scope`、`introduced_by_unit`、`conventions`（含 `key`、`subject`、`value`、`text`、`explicitness`、`evidence_spans`）、`local_symbols`（含唯一 `symbol`、`role`、`meaning`、可选 `domain` 与 `evidence_spans`）。
- **常见错误**：每一步证明复制一份 scope；漏挂已有章级 `parent_scope`；用 ProofContext 的临时假设污染来源方言；推断出来的约定（`inferred`）不标明。
- **工具**：已确认 `propose_changes`（`kind: "dialect_scope"`，放 `proposed_objects`，支持 `create` / `edit` / `retire`）、`graph.get`、`graph.neighborhood`（`edge_types: ["scope_of"]`）。

### 内聚守卫、分支与排除边界（`guards` / `branches` / `exclusions`）

- **什么时候创建**：目标定理或题型存在互斥/重叠情形划分（如有限等比和的 $x \neq 1$ 常规分式与 $x = 1$ 退化常数和）、或存在必须排除的无定义/发散/超范围边界（如实级数 $|x| \ge 1$ 发散、分母为零、齐次定理不覆盖非齐次自由项）时，直接内聚写在 `semantic_entity` 的 `declaration` 或 `problem_schema` 内。
- **前置条件**：确认每条 `branches[].conclusion`（或 `task`）都是真正的数学命题而非操作提示语；能说明 `guard_partition`（`partition | disjoint_partial | overlapping | unspecified`）；共享对象文本已完全去除单书公式编号（如 `(80)`、`(83)`）。
- **关键字段**：`guards`（`guard_id`、`label`、`predicate`）、`guard_partition`、`branches`（`branch_id`、`guards`、`is_degenerate`、`binders`、`assumptions`/`constraints`、`conclusion`/`task`）、`exclusions`（`case`、`kind`: `undefined | diverges | out_of_scope | counterexample`、`reason`）；对齐线用 `target_branches` 指向所覆盖的 `branch_id`。
- **常见错误**：把同一结论的两条证明方法写成 `guards`；把“某情形不能直接套本定理”的说明文字伪装成第二条 `branch`（应进 `exclusions`）；同一情形既建 `branch` 又建 `exclusion`；对齐多分支对象时漏写 `target_branches` 与 `lost_information`。
- **工具**：已确认 `propose_changes`（内聚于 `kind: "semantic_entity"`、`kind: "transport"`、`kind: "theory_adapter"`，并由 `kind: "alignment"` 的 `target_branches`/`target_guards` 与 `kind: "evidence"` 的 `broken_guards` 精确指向）。

### E1 共享子类：`mathematical_object`、`proof`、`method_pattern`

- **什么时候创建**：
  - `mathematical_object`：需要在多种表示核之间共享同一个具体数学个体（如数列 $(2^n)$、标准正态分布）时；
  - `proof`：提炼跨来源共享的证明路线（**不能拿原书 `source_unit(proof)` 直接充当**）；**默认先写轻量 `outline_steps`（`outline_only`）**，仅当需要追踪分支假设隔离或把账/反例挂到单步时才挂 `root_state`/`transition_refs`/`inference_refs`；
  - `method_pattern`：提炼跨题复用的方法套路；填 `applicability_guards`、`input_contract`、`output_contract`、`instance_refs`（指向共享 `proof` 或来源 `proof`/`solution`/`method`）与可选检索线索 `trigger_cues`（E-H2）；单实例先记为候选（`candidate_single_instance`），第 2 个独立实例出现后由服务端自动升格为 `promoted_multi_instance`。
- **常见错误**：自填只读派生字段 `structural_completeness` / `promotion_status`；把单道普通练习硬造 `method_pattern`；把 `instance_refs` 指向 `example` 而非 `proof`/`solution`/`method`。
- **工具**：已确认 `propose_changes`（`kind: "semantic_entity"`）、`workspace.search`（可传 `semantic_kind` 过滤）、`graph.get`。

## 表示和证明结构

### RepresentationBinding（表示绑定）

- **什么时候创建**：一张来源 `DialectScope` 需要将本节局部符号映射到某个共享 `RepresentationCore` 的载体与算子上时创建；同一张约定卡可分别通过多条绑定连向不同表示核（如同时绑定数列表示核 $R_{\text{seq}}$ 与形式幂级数表示核 $R_{\text{fps}}$）。
- **前置条件**：目标 `RepresentationCore` 与来源 `DialectScope` 已存在或同提案创建；被映射的 `local_symbol` 已在 `DialectScope.local_symbols`（或父约定卡）中声明。
- **关键字段**：`dialect_scope`、`representation`、`symbol_map`（`>= 1`，`local_symbol` $\to$ 目标载体数学表达式 `target_expr`）、`index_and_domain_adaptations`（下标偏移或首项补零说明）、`lost_information`（如剥离实收敛半径）、`evidence_spans`（`>= 1`）、`status`（候选态）、`map_label`；因剥离定义域产生的待核条件可新建 `debt` 直接挂在该 `representation_binding` 上。
- **常见错误**：误放进 `proposed_relations`（应放 `proposed_objects`）；把 `target_expr` 写成“特征多项式”之类自然语言名词而非目标载体表达式；把表示绑定当跨表示运输证明；漏记首项补零或收敛域剥离。
- **工具**：已确认 `propose_changes`（`kind: "representation_binding"`，放 `proposed_objects`，支持 `create` / `edit` / `retire`）、`graph.get`、`graph.neighborhood`（`edge_types: ["binds_representation"]`）。

### RepresentationCore（表示核 R）

- **什么时候创建**：定理或解法跨越了真正不同的数学承载空间与算子集合（如离散数列空间 $\mathbb{N} \to R$、形式幂级数环 $R[[X]]$、部分分式空间、多项式定积分载体）时创建；先通过 `workspace.search { kinds: ["representation_core"], scope: "investigation" }` 查重，同一表示只建一个可复用 `RepresentationCore`。
- **前置条件**：写清承载空间 `carrier`、核心合法算子 `operations` 与等价判据/合法域 `invariants_and_domain`；`preferred_labels` 具备中英双语标签；`represented_object` 与载体真实普适度一致。
- **关键字段**：`home_theory`、`preferred_labels`、`plain_label`、`aliases`、`carrier`、`represented_object`、`binders`、`operations`（`name`、`signature`、`note`）、`invariants_and_domain`、`conventions`、`mathlib_baseline`（`status: "unchecked"`）、`uses_entities`、`description`。
- **常见错误**：同一表示内的代数递推或归纳法硬拆成第二个表示核；把普适载体（如普通母函数）窄绑到特例子概念上；改个变量名就重复新建表示核。
- **工具**：已确认 `propose_changes`（`kind: "representation_core"`，放 `proposed_objects`，支持 `create` / `edit` / `retire`）、`workspace.search`、`graph.get`、`graph.neighborhood`（`edge_types: ["binds_representation", "in_theory", "of_concept"]`）。

### OperationalProfile（运行特性）与 TheoryAdapter（理论适配器）

- **什么时候创建**：
  - `operational_profile`：同一 `RepresentationCore` 需要区分不同粒度（`L0 | L1 | L2 | custom`）、受众（`learner_intro | learner_proof | cas_probe | lean_kernel | general`）或成本说明时创建，**不要为了换粒度而克隆 `RepresentationCore`**；
  - `theory_adapter`：多条 `Alignment` 或 `RepresentationBinding` 共享同一套跨方言/跨理论的符号映射与假设强弱翻译时提取为可复用适配器；若 `lost_information` 非空且无 `inverse_guards`，禁止声明 `directionality: "bidirectional"`（触发 `contradictory_bidirectionality`）。
- **关键字段**：`operational_profile` 填 `representation_core`、`label`、`granularity`（身份字段不可改）及可选 `audience_kind`/`preferred_operators`/`cost_notes`；`theory_adapter` 填 `label`、`source`（`DialectScope` 或 `theory`）、`target_theory`、`directionality`（身份字段不可改）及非空 `symbol_map` 或 `assumption_map`。
- **工具**：已确认 `propose_changes`（`kind: "operational_profile" | "theory_adapter"`，支持 `create` / `edit` / `retire`）、`graph.get`、`graph.neighborhood`（`profile_of`、`adapts_from`、`adapts_to`）。

### X（可展开宏 `macro`）

- **什么时候创建**：重复的定义展开、见证集、切分、换元或桥接步骤确实会遮住主链，且能明确给出展开引用时创建；建前先 `workspace.search { kinds: ["macro"], scope: "investigation" }` 查重。X 是压缩，不是偷藏前提。
- **前置条件**：提供非空 `expansion_refs`（`[{ kind, id }]`）；若为空则必须同时填写 `trust_boundary_note` 与非空 `evidence_refs`（否则 `unexpandable_macro`）；禁止循环展开（`macro_cycle`）。
- **关键字段**：`label`、`extension_kind`（`definition | schema | bridge | view`）、`parameters`、`contract`（前三者不可 `edit`）、`expansion_refs`、`scope`、可选 `declaration`/`method_pattern`/`trigger_cues`（E-H2，可被 `workspace.search` 命中）/`value_notes`/`evidence_refs`；`validity`、`reuse_sites` 与 `extension_event` 由服务端派生。
- **常见错误**：用 X 隐藏缺失证明；把真正跨表示的保持引理压成 X；填了空 `expansion_refs` 又没给边界说明与证据。
- **工具**：已确认 `propose_changes`（`kind: "macro"`，支持 `create` / `edit` / `retire`）、`workspace.search`、`graph.get`、`graph.neighborhood`（`expands_to`、`implements_method`、`invokes_macro`）。

### ProofContext / ProofState / ProofTransition / ExpressionCandidate（证明局部四元组）

- **什么时候创建**：**按需下钻**——只有当轻量 `proof(outline_only)` 不足以表达分支临时假设隔离（如 $a=0$ vs $a\ne 0$）、逐步代入（`instantiations`）或单步挂账/反例时，才创建证明局部四元组。`proof_context` 与 `proof_state` **不可变**（仅 `create`/`retire`，改假设须建新分支上下文）。
- **前置条件**：分清长期来源方言（`dialect_scope`）与分支临时假设（`proof_context.introduced_assumptions[]`，含域内唯一 `assumption_id`）；`proof_transition.used_assumptions` 必须全部位于每个输入状态上下文的祖先链内（兄弟分支偷用会直接报 `assumption_out_of_scope`）；`expression_candidate.candidate_status` 只能写 `parsed | disambiguated | rejected`（禁写 `typechecked`）。
- **关键字段**：`proof_context`（`parent_context`、`dialect_scope`、`branch_label`、`introduced_locals`、`introduced_assumptions`、`discharged_assumptions`；服务端计算 `effective_context_hash` 并在读时物化 `effective_assumptions`）；`proof_state`（`context`、`state_kind`: `open | closed`、`goals`）；`proof_transition`（`transition_kind`、`input_states`、`output_states`、`operator_label`、可选 `used_assumptions`/`instantiations`/`transport_ref`/`evidence_refs`）；`expression_candidate`（`surface_latex`、`dialect_scope`、可选 `proof_context`/`symbol_refs` 支持 `<scope>#sym/<id>`、`candidate_status`）。
- **常见错误**：把整个 `DialectScope` 复制到每步；试图 `edit` 不可变的 `proof_context`/`proof_state`；兄弟分支互借假设；把 `state_kind: "closed"` 当成 `trust.proof = verified`。
- **工具**：已确认 `propose_changes`（`kind: "proof_context" | "proof_state" | "proof_transition" | "expression_candidate"`）、`graph.get`、`graph.neighborhood`（`preset: "proof_local"`）。

### D 边（固定表示内推理 `inference`）

- **什么时候创建**：同一 `RepresentationCore` 内，由若干前提状态共同（`aggregation: "AND"`）推出一个结论状态（多条 `inference` 共享同一 `conclusion` 形成 OR 选择）时创建。
- **前置条件**：`conclusion` 与所有 `premises` 须归属同一表示核（否则 `cross_representation_inference`）；禁止自环（`self_cyclic_inference`）与展开环（`inference_expansion_cycle`）；`level: "macro_level"` 必填 `macro_ref`。
- **关键字段**：`representation`、`conclusion`、`premises`、`aggregation: "AND"`（四者不可 `edit`）、`level`（`tactic_level | kernel_level | macro_level`）、`operator_label`、可选 `macro_ref`/`witness_transition`/`expands_to`/`evidence_refs`；读时自动给出 `direction_semantics`（搜索 `goal_to_premises`、证书 `premises_to_goal`）与只读 `certification_status`（`candidate | certified`）。
- **常见错误**：用 `inference` 跨越两个 `representation_core`；缺形式证书误以为会阻断（实际允许暂存并标 `candidate`、`trust.proof = none`）；把原文 `proves` 当形式证书。
- **工具**：已确认 `propose_changes`（`kind: "inference"`，支持 `create` / `edit` / `retire`）、`graph.get`、`graph.neighborhood`（`preset: "proof_local"`）。

### T 边与重建证书（跨表示运输 `transport`）

- **什么时候创建**：真正跨越两个不同 `RepresentationCore`（如数列 $R_{\text{seq}}$ $\to$ 形式幂级数 $R_{\text{fps}}$ $\to$ 实数点态求值 $R_{\text{eval}}$），且需要独立保持条件、重建映射或单独挂账/局部拒绝时创建；建前先 `workspace.search { kinds: ["transport"], scope: "investigation" }` 查重。若只是同表示代数变换，降为 `proof_transition`/`inference`/`macro`。
- **前置条件**：`source_representation != target_representation`（否则 `same_representation_transport`）；`transport_tier: "equivalence"` 必须提供 `reverse_map`（否则 `missing_reverse_map`）；带收敛半径等边界限制的求值转换单独建为单向 `goal_reduction`，并写清 `preconditions`、`lost_information` 与 `exclusions`，方便用户只拒该边界运输而保留纯形式推导；`proof_transition.transport_ref` 反向调用非 `equivalence` 运输须具备带 `reverse_evidence_refs` 的 `reverse_map` 或显式 `reverse_transport`（否则 `unidirectional_transport_reversal`）。
- **关键字段**：`label`、`source_representation`、`target_representation`、`transport_tier`（`goal_reduction | embedding | equivalence | theory_morphism | heuristic_analogy`；前三者不可 `edit`）、`forward_map`、可选 `reverse_map`/`preconditions`/`preserved_invariants`/`lost_information`/`exclusions`/`rebuild_evidence_refs`/`reverse_evidence_refs`/`witness_transitions`。
- **常见错误**：把同义改写或同表示代换标成 `transport`；把有收敛域限制的单向求值硬标成 `equivalence`；把无条件双程与有条件求值混在一条运输里导致用户无法局部拒绝。
- **工具**：已确认 `propose_changes`（`kind: "transport"`，支持 `create` / `edit` / `retire`）、`workspace.search`、`graph.get`、`graph.neighborhood`（`transports_from`、`transports_to`、`uses_transport`）。

## Debt、引理、证据和失败

### Debt 挂账（跨全端点与六类 `failure_mode`）

- **什么时候创建**：核心对象、对齐线、表示绑定、单步过渡或跨表示运输确实依赖一个尚未补齐的前提或收敛条件时创建原子 `debt`；不存在具体风险时不要凭空凑账。
- **六类 `failure_mode`**：`theorem`（去掉后定理结论失败）、`statement`（原陈述不适用或无定义）、`route`（仅当前证明路线失效）、`step`（单个证明步失效）、`branch`（当前分支遗漏条件，如未证 $a\ne 0$ 直接除）、`transport`（跨表示运输/求值边界条件未证）。
- **前置条件**：写明 `debt_kind`、`attached_to`（支持 `alignment`、`semantic_entity`、`representation_core`、`representation_binding`、证明局部四元组、`evidence`/`theory_adapter`/`operational_profile`、`inference`/`transport`/`macro` 与 `source_unit`）、`obligation`、`quantifier`、`failure_mode`；`status` 只能写 `open` 或 `claimed_paid`（附 `paid_by`），`paid`/`waived` 仅由用户确认。
- **常见错误**：把 guard/引理当 `debt`；写一条笼统大债而不指明具体步骤/运输；把 `branch`/`transport` 失败误写成整条 `theorem` 失败。
- **工具**：已确认 `propose_changes`（`kind: "debt"`，支持 `create` / `edit` / `retire`）、`graph.get`、`graph.neighborhood`（`debt_on`、`paid_by`）。

### 派生引理 L

- **什么时候创建**：事实由定义或已列条件推出，并被至少一条核心边/证明消费时创建；它不是额外假设。
- **前置条件**：写完整陈述、量词、前提与 `uses_entities`；若用于偿还某笔 `debt`，通过 `debt.paid_by` 建立可追踪引用。
- **关键字段**：使用 `semantic_entity`（`semantic_kind: "declaration"`, `declaration_kind: "lemma"`），配合 `proof` 与 `evidence` 记录依据。
- **常见错误**：把未证明的关键假设命名为引理；不给原文或计算/推理支撑。
- **工具**：已确认 `propose_changes`（`kind: "semantic_entity"` + `kind: "evidence"`）。

### 结构化证据与反例见证（`evidence`）

- **什么时候创建**：需要把原文定位（`source_quote`）、已落盘的 `sage.probe` 精确计算（`computation`）、具体反例见证（`counterexample`）、已通过的 `lean.check` 回执（`typecheck` / `kernel_certificate`）或非证明分析（`llm_analysis`）正式桥接到地图对象上时创建。
- **签发与反例纪律**：
  - `computation` 必须绑定本地已存在的 `sage_receipt`；`typecheck`/`kernel_certificate` 必须绑定 `checked` 的本地 `lean_receipt`；禁止提议 `parser_output` / `human_review`（`forbidden_evidence_kind`）；
  - `counterexample` 必须先尽量用 `sage.probe` 实算取回执，写明精确 `refutation_scope`（`step | branch | transport_direction | adapter | statement`）、`witness_summary`（`assignment`、`expected_if_valid`、`actual`）及可选 E-H1 `broken_guards`（指向目标内的单条 `guard_id`），并在 `caveats` 中申明**不把局部反例扩大成否定整条定理**；
  - 挂接任何 `evidence` 均不自动抬升 `TrustRecord.proof`。
- **关键字段**：`evidence_kind`、`supports`、`source_spans`、`receipt_refs`、`refutation_scope`、`broken_guards`、`witness_summary`、`summary`、`caveats`（仅 `summary`/`supports`/`caveats` 可 `edit`）。
- **常见错误**：用一条空泛说明当证据；无 `sage_receipt` 编造 `computation`；把 $x=1$ 处发散反例写成否定形式幂级数通项。
- **工具**：已确认 `sage.probe` / `lean.check` + `propose_changes`（`kind: "evidence"`，支持 `create` / `edit` / `retire`）、`graph.get`、`graph.neighborhood`（`evidences`、`supported_by`、`backed_by_span`）。

### 第二路线与多证明对比

- **什么时候创建**：同一共享 `declaration` 存在两条独立证明思路（如 SVD 路线 vs 投影/勾股路线）时，各自建立独立的 `semantic_entity(proof)`（指向同一 `target_declaration`），必要时再按需挂各自的 `proof_context`/`proof_state`/`proof_transition`/`inference`/`transport`，而不是把两条路线混成一个对象或伪装成 `declaration.branches`。
- **常见错误**：把不同证明方法写成 `guards`；未核对各自的前提与 `debt` 就宣称两条路线等价。
- **工具**：已确认 `propose_changes`（多条 `semantic_entity(proof)` + 各自按需挂载的证明局部与演绎对象）、`get_change_set`。

### TrustRecord（服务端/用户专属，禁止 Agent 写入）

- **边界**：`TrustRecord` 的全部轴（`provenance`、`parse`、`segmentation`、`typing`、`proof`、`alignment`、`curation`）以及 `structural_completeness`、`promotion_status`、`certification_status`、`verification_status`、`validity` 均由服务端校验管线或用户在 Desktop 显式审核时写入；提案中严禁夹带 `trust` 或上述保留字段（触发 `forbidden_trust_claim` / `forbidden_server_field`）。

## 高频复合字段 JSON 骨架速查（`propose_changes` 零试错对照）

提交语义/表示/证明局部/演绎层 `propose_changes` 前，核对以下易踩坑字段形状（服务端均开 `deny_unknown_fields`）：

- **`preferred_labels`（`semantic_entity` / `representation_core`）**：键名是 `label`（不是 `text`），`lang` 写 `"zh"` / `"en"`：
  ```json
  [{"lang": "zh", "label": "正交分解"}, {"lang": "en", "label": "Orthogonal decomposition"}]
  ```
- **`StructuredText`**（对象而非裸字符串；`format` 默认 `"markdown+tex"`，可选 `evidence_spans` / `note`）：
  - 适用于 `declaration.{assumptions[], statement, definiens}`、`guards[].predicate`、`branches[].{assumptions[], constraints[], conclusion, task}`、`exclusions[].case`、`representation_core.{carrier, operations[].signature, invariants_and_domain[]}`、`transport.{forward_map, reverse_map}`、`macro.contract`、`method_pattern.{input_contract, output_contract, trigger_cues[]}`、`representation_binding.{symbol_map[].target_expr, index_and_domain_adaptations[]}` 等：
  ```json
  {"text": "$F_{U,t}(x) = x_U + (1-t)x_{U^\\perp}$", "format": "markdown+tex"}
  ```
- **`semantic_entity` 嵌套主体与 `guard_partition`**：
  - `declaration_kind` / `assumptions` / `definiens` / `statement` / `guards` / `guard_partition` / `branches` / `exclusions` 必须嵌套在 `declaration: {...}`（或 `problem_schema: {...}`）内，不能放在 `semantic_entity` 顶层；
  - `declaration_kind: "definition"` 必填 `declaration.definiens`；`axiom | theorem | lemma | proposition | conjecture` 必填 `declaration.statement`；
  - `guard_partition` 是对象（键名 `status`，不是裸字符串也不是 `kind`）：
  ```json
  {"status": "disjoint_partial", "note": "仅列出代表性参数分支"}
  ```
- **`alignment.source` 与 `alignment.source_context`（`SourceContext` 三选一）**：
  - `source` 为字符串 ID（`source_unit` / `expression_candidate` / `semantic_entity` / `$new:...`），或局部符号对象 `{"dialect_scope": "<id|$new:...>", "symbol_id": "<symbol_id>"}`；
  - `source_context` 必须严格符合以下三者之一（无约定卡时键名是 `"binding": "uncontextualized"`，不是 `"uncontextualized": true`）：
  ```json
  {"dialect_scope": "$new:exScope"}
  {"home_theory": "$new:theory"}
  {"binding": "uncontextualized", "reason": "来源片段自含约定，无需额外方言卡"}
  ```
- **`dialect_scope.conventions[]`**：`key` 仅允许 `"sequence_index_origin" | "notation" | "terminology" | "baseline" | "other"`；`value` 必须是标量 `bool | integer | string`；`explicitness` 为 `"explicit" | "inherited" | "conventional" | "inferred"`。
- **其他高频嵌套结构**：
  - `Binder`：`{"name": "t", "type": "ℝ", "role": "parameter"}`（键名 `type`，`role`: `universal | index | parameter`）；
  - `required_assumptions[]`：`{"text": "...", "debt": "<可选 id|$new:...>"}`；
  - `lost_information[]`：`{"short": "...", "claim": "...", "direction": "target_has_source_lacks | source_has_target_lacks | both"}`；
  - `debt.paid_by[]`：`{"ref": "<id|$new:...>", "note": "..."}`；
  - `macro.expansion_refs[]`：`{"kind": "proof | proof_transition | inference | transport | evidence", "id": "<id|$new:...>"}`；
  - `edit` 的 `changes` 中可空字段（`FieldChange`）：`{"action": "set", "value": ...}` 或 `{"action": "clear"}`（省略该键即保持不变）。

## E1–E4 场景选型速查（先轻后重，按问题模式克制）

| 数学场景 | 推荐最小对象组合 | 刻意不做的事 |
| --- | --- | --- |
| **卡壳：形式恒等式与代值边界冲突**（如 $a_n=2^n$ 在 $x=1$ 处发散） | 双程 `transport(equivalence)`（数列 $\leftrightarrow$ 形式幂级数）+ 独立单向 `transport(goal_reduction, |x|<1/2)` + `sage.probe` 支撑的 `evidence(counterexample, refutation_scope="transport_direction", broken_guards=["radius_half"])` + 挂在求值运输上的 `debt(transport)` | 不把两条运输揉成一条；不否定形式推导；`unblock` 模式下不铺开完整证明状态树 |
| **分支假设隔离**（如 $ax=b$ 分 $a=0$ 与 $a\ne 0$） | `proof_context`（root → zero / nonzero 各自带 `introduced_assumptions`）+ `proof_state` + `proof_transition(case_split / apply)`（带 `used_assumptions` 与 `instantiations`）+ `inference(AND)`；遗漏 $a\ne 0$ 的非法直除在 `st.root` 下挂 `debt(branch)` | 不把临时分支假设塞进 `dialect_scope`；不把“缺形式证书”当报错阻断 |
| **沉淀跨题方法**（如连续两道线性递推都用普通母函数） | 共享 `semantic_entity(proof)`（先写 `outline_only`）+ `semantic_entity(method_pattern)`（带 `applicability_guards` 与 `trigger_cues`，第 1 题记候选，第 2 题补 `instance_refs` 自动升格）；仅当步骤反复遮住主链时再抽 `macro` | 不为单道习题硬造 `method_pattern` 或 `macro`；不手填 `promotion_status` |
| **同一表示换教学/计算粒度或跨章翻译** | 在既有 `representation_core` 上挂 `operational_profile`；多条对齐共享同一套符号翻译时抽 `theory_adapter`（注明 `lost_information`） | 不为换粒度克隆第二个 `representation_core`；不改已有表示核的 `carrier` |

## 何时调整、拆分、合并、废弃

有新来源或理解时用新 revision；同接口且证据表明确实同一对象才合并。一个 R 承载两种 carrier 就拆 R；一个来源单元含两个承诺就拆来源单元并保留关系。候选路线失败记录 record_failure 后保留历史，正式退役由用户/Desktop 完成。任何合并都不能抹掉 DialectScope、ProofContext、Debt、guard、证据或失败记录。

