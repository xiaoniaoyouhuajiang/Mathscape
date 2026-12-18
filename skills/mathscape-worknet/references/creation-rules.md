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
- **工具**：已确认 `propose_changes`（内嵌于 `kind: "semantic_entity"` 与 `kind: "alignment"` 的 `target_branches`）；证明路线级实例守卫 `rdtx.upsert_guard` 仍为【假定】。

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

### X（宏）

- **什么时候创建**：重复的定义展开、见证集、切分、换元或方法模式会遮住主链时创建宏；X 是压缩，不是偷藏前提。
- **前置条件**：能列出完整展开、输入输出接口和所有 side Debt/guard；被核心边消费的中间载体另建 R。
- **关键字段**：宏接口、展开子图/局部定义、分支、量词、消费它的边、是否 view/App。
- **常见错误**：用 X 隐藏缺失证明；把真正跨表示的保持引理压成 X；把 view/App 放进核心偏序。
- **工具**：rdtx.upsert_node(rdtx_kind=X)【假定】、rdtx.upsert_edge【假定】。

### ProofContext / ProofState

- **什么时候创建**：进入一条证明路线时建 ProofContext；目标变成新子目标、引入/解除局部声明或分支状态改变时建新 ProofState。
- **前置条件**：已有 object、路线和来源引用；能区分长期来源方言与本题局部 binder/假设。
- **关键字段**：所属路线、父 context、局部 binder、临时假设、当前 goal、状态 revision、产生它的 D/T 边。
- **常见错误**：把整个 DialectScope 复制到每步；覆盖旧 state；把局部 witness 写成全局前提。
- **工具**：emir.upsert_proof_context / emir.upsert_proof_state【假定】。

### D 边

- **什么时候创建**：同一表示内，由定义、已登记 Debt/guard/L 和已有边可逐步推出结论时创建。
- **前置条件**：两端在同一 R/ProofState；列出所有非定义性前提、消费的 Debt/guard/L 和偏序位置。
- **关键字段**：edge_id、from/to、分支、前提、结论、消费索引、状态、序、证据。
- **常见错误**：用 D 跨越两个 carrier；漏记跨分支消费者；把原文 proves 当形式证书；把“看起来等价”当 D。
- **工具**：rdtx.upsert_edge(edge_kind=D)【假定】。

### T 边与重建证书

- **什么时候创建**：目标 R 引入源定义不能直接展开的新语义对象/算子，且需要独立保持引理时创建硬 T。若只是换坐标、同表示换元或定义性计算，降为 D/X/view。
- **前置条件**：通过 I3 的最小不可消除性判断；若删 T 后已有源内 D/X 能重建全部结论，就不能保留硬 T。
- **关键字段**：源/目标 carrier、精确保持引理、量词、适用分支、重建映射、证据端点、实例 guard、消费者。
- **常见错误**：把同义改写标成 T；T 没有保持引理或重建映射；把 T1@λΦ 当新硬 T 类型；跨表示误用 D。
- **工具**：rdtx.upsert_node(rdtx_kind=T)、rdtx.upsert_edge(edge_kind=T)【假定】。

## Debt、引理、证据和失败

### Debt 三类

- **什么时候创建**：核心边的成立确实依赖一个可去掉的假设时创建原子 Debt；不存在失败见证时不要保留该分支 Debt。
- **theorem-Debt**：去掉后对象的定理结论失败。例如 T12 Debt-μP 由 W-μ 见证 KL 变负；写 scope=A/B-lo/B-att，不扩到 B-up。
- **statement-Debt**：去掉后原 object 陈述因定义域、类型或算子适用性失效，但不据此断言自然扩展结论失败。例如 T12 Debt-μfin-up 的 W-μ∞ 使 ∫Φ dμ 成为 ∞−∞，记录 statement_applicability / premise_inapplicable / integral_indeterminate。
- **route-Debt**：只说明当前路线需要它。例如 T12 RD-μpos 仅服务 B-up 的平移截断路线；见证域写扩展域 D_up^0，并记录 proof_route / route_failure / normalization_route_failure。若是对象外域扩展且不是被移除的域条件，标 route-extension note，不进核心 I2/I6。
- **前置条件**：每条写 debt_kind、failure_target、scope/量词、consumer、保持其余 Debt/guard/结论前提不变的具体 witness；不同分支类型不同就拆 ID。跨分支消费要把被消费 Debt/guard 和传递 consumer 放进偏序，不能默认全局清偿。
- **常见错误**：把 guard/L 当 Debt；写一个“所有 Debt”大债；把 B-up 消费 B-lo 的 Debt；用不满足其他前提的反例；把 route-Debt 写成定理失败。
- **工具**：挂在对齐线或共享对象上的地图 Debt 已支持 `propose_changes`（`kind: "debt"`，`status` 最多写 `claimed_paid` 并附 `paid_by`，`paid`/`waived` 由用户确认）；路线级失败见证 `rdtx.record_failure`【假定】。

### 派生引理 L

- **什么时候创建**：事实由定义或已列 Debt 推出，并被至少一条核心边消费时创建；它不是额外假设。
- **前置条件**：写完整陈述、量词、输入 Debt/guard、输出和 consumer；若作为 Debt 清偿物，consumer 索引必须可追踪。
- **关键字段**：L id、陈述、作用域、依据、消费边、证据。
- **常见错误**：把未证明的关键假设命名为 L；L 没有端点；把 L* 聚合成一条 evidence。
- **工具**：rdtx.upsert_lemma【假定】。

### 每边证据

- **什么时候创建**：每条核心 D/T（以及被核心边消费的必要 L/保持引理）一边一行；X 是否需要端点按 v0.5.1 的 N/A 规则处理并写理由。
- **前置条件**：已有唯一 edge_id 和可回溯 locator/span/proves|states 关系。
- **关键字段**：edge_id、等级 complete|partial|待补、来源（外部或“非外部·自包含”）、覆盖量词、分支、边界、locator、待核说明。
- **常见错误**：用“见表”、L*、D-* 聚合；作者笔记当端点；只支撑方法却标 complete；漏写分支边界。
- **工具**：rdtx.attach_edge_evidence【假定】；定位先用已确认读工具。

### 失败记录（I6）

- **什么时候创建**：Debt 或分支边界有可检查的失败见证，或路线实际失败时创建；失败是一等记录，不删除节点。
- **前置条件**：见证保持其余 Debt、guard 和结论前提；每个被击穿的分支单独记录，可共用 witness id；填写 failure_target、顶层 failure_type、failure_subtype、branch。
- **关键字段**：目标（节点/边/分支结论）、scope、witness、theorem_conclusion|statement_applicability|proof_route、no_solution_or_minimum_absent|limit_nonexistent_or_wrong|rate_or_order_changed|premise_inapplicable|branch_conclusion_mismatch|route_failure，以及 subtype（如 integral_indeterminate、normalizer_invalid、normalization_route_failure）。Z=0 或 +∞/log Z 不可定义用 normalizer_invalid；只有 ∞−∞ 用 integral_indeterminate。对象许可扩展值且结论仍失败时 target 才可为 theorem_conclusion。
- **常见错误**：写“待讨论”；同一见证同时偷偷去掉多条 Debt；把 J 不实值写成 theorem failure；把无失败见证伪造成记录。
- **工具**：rdtx.record_failure【假定】。

### 第二路线与 (O,ρ) 等价

- **什么时候创建**：第一条路线完成后有独立证明思路（如 T04 α=SVD、β=投影/勾股，或 T12 α=Jensen、β=逐点不等式+倾斜测度）时，复制对象承诺而不是复制旧边，建立新 ρ。
- **前置条件**：两条路线都带同一 object_ref，各自完成 I1–I7；没有字段缺失、未登记 consumer 或 undecidable_under_current_criteria 才能比较。
- **关键字段**：路线 id、R/D/T/X、Debt scope、规范化保持引理签名、失败语义键 failure_target–branch–conclusion、跨分支传递消费者、比较结果。改名、写作顺序、X 展开/折叠不影响比较；不同路线可都合格但不等价。
- **常见错误**：把两条路线合并成一个对象等价类；比较单条边；用字面 edge id 比较；未补 I5 就宣布等价。
- **工具**：rdtx.upsert_node / rdtx.upsert_edge【假定】、get_change_set【已确认】。

### TrustRecord

- **什么时候创建**：需要记录来源、解析、切分、类型、证明、对齐或整理轴的当前状态时创建；不是“网建完自动可信”。
- **前置条件**：有对应证据和审查范围；区分 candidate/staged/accepted；模型 confidence 不算审查者。
- **关键字段**：对象 ref、轴、状态、证据、审查者/用户接受回执、时间和 revision；只更新声明的轴。
- **常见错误**：用一个总分覆盖所有轴；用 Lean 通过替代来源忠实；agent 自填 accepted_by；把 proves 当 Trust 证书。
- **工具**：emir.upsert_trust_record【假定】；正式接受由 Desktop 用户操作。

## 何时调整、拆分、合并、废弃

有新来源或理解时用新 revision；同接口且证据表明确实同一对象才合并。一个 R 承载两种 carrier 就拆 R；一个来源单元含两个承诺就拆来源单元并保留关系。候选路线失败记录 record_failure 后保留历史，正式退役由用户/Desktop 完成。任何合并都不能抹掉 DialectScope、ProofContext、Debt、guard、证据或失败记录。

