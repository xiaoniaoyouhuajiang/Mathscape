# EMIR 核心对象经 propose_changes 入图

**E · 范围提案，未冻结**　[首发路线](../roadmap.md) · [任务](../backlog.md) · [现行语义写契约](../semantic-write-contract.md) · [审核与拆分决定](inquiry-anchored-learning-map-v0.1.md)

负责人提出的首发要求是 **EMIR 所有核心节点都能通过 `propose_changes` 提议**。本表把“已经能写”“有局部表达”“还缺写法”拆开。首发需要逐项核销，分类建议不构成缩减范围的授权。示例中的候选名不属于当前 API。

## 1. 如何判定覆盖

1. 调用者能给出合法的结构化提案，包含必要的引用、边端点、证据、适用域及归属。新增对象能被同一提案后续条目引用。不得要求用户手工改库、手填保留字段或另走直接写图工具。
2. 暂存能读回，审核页展示数学内容、差异和依赖。接受、拒绝、部分拆分、修订和退役遵循各类对象的身份约束。允许只创建的种类须有明确理由与反向测试。
3. 接受后重新打开能定位对象及来源，能从相邻对象找回关系。派生视图能回指生成它的提案条目与修订。若用户需单独引用、质疑、修订某项，必须说明其独立身份如何保持。
4. 验收证据至少含实际请求、诊断、逐条决定、稳定 ID 与重开后的读回断言。枚举、截图、教程、`artifact.stage` 和 Agent 自述均不能单独证明覆盖。用户的接受不代表证明通过或提升 Trust。

## 2. 当前写接口

基线 `a26053e`，工具版本 `mathscape-mcp/29`。以 [MCP 分派](../../crates/mathscape-mcp/src/tools/propose.rs)、[语义分派与编辑白名单](../../crates/mathscape-mcp/src/tools/propose/semantic.rs)、[领域载荷](../../crates/mathscape-domain/src/semantic/mod.rs) 为准。下表是静态能力盘点，E5 仍须逐项实跑。

| 提案 kind | create | edit | retire | 对应 EntityKind | 已表达的内容及边界 |
| --- | --- | --- | --- | --- | --- |
| `source_span` | 是 | 否 | 否 | `SourceSpan` | 不可变证据，跟随引用它的审核条目 |
| `source_unit` | 是 | 是 | 否 | `SourceSemanticUnit` | 来源局部单元，含 proof、proof_step、method 等。无法代替共享证明 |
| `source_relation` | 是 | 是 | 是 | `SourceUnitRelation` | 书内关系。创建、编辑走 `proposed_relations`，退役兼容两个数组 |
| `semantic_entity` | 是 | 限字段 | 是 | `SemanticEntity` | concept、theory、declaration、problem_schema。含结构化守卫、分支、排除项 |
| `dialect_scope` | 是 | 限字段 | 是 | `DialectScope` | 约定、父域、局部符号表。不得塞入证明分支的临时假设 |
| `alignment` | 是 | 限字段 | 是 | `Alignment` | 来源单元到共享实体，含参数、项号、损失和证据。端点变更受限 |
| `debt` | 是 | 限字段 | 是 | `Debt` | 义务、依附对象、失败说明与偿还线索。Agent 只能提出已偿还主张 |
| `representation_core` | 是 | 限字段 | 是 | `RepresentationCore` | 已有 R 载体、操作及描述 |
| `representation_binding` | 是 | 限字段 | 是 | `RepresentationBinding` | 来源方言及符号到共享表示的绑定 |

除来源关系的特殊规则外，其余八类放在 `proposed_objects`。这九类是接口条目，不能据此宣称只有九种数学对象。尤其不要把 `source_unit` 的 `payload.kind = proof` 与 `semantic_entity` 的共享证明混为一谈。

## 3. 待补矩阵与核心域裁决

按 EMIR v0.2 第 4–9、12、15 节和 R/D/T/X 第 7–12 节核对，以仓库内 [EntityKind](../../crates/mathscape-domain/src/entity.rs)、[数据模型](../data-model.md)、[逐类创建规则](../../skills/mathscape-worknet/references/creation-rules.md) 交叉检查。外部研究规范不随仓库分发，表中列出决定所需的具体语义。

| 族 | 现状与风险 | E0 建议的交付方式 | 最小反例 / 失败判断 |
| --- | --- | --- | --- |
| E1 共享实体 | 缺 `mathematical_object`、`proof`、`method_pattern` 三个共享子类 | 分别提供对象身份、证明目标与路线引用、可复用方法的参数和适用条件。方法升格需能指回多个可靠实例 | 同名对象误并、原书一段 proof 直接充当共享证明、单次技巧无条件泛化 |
| E2 证明局部结构 | `ProofContext`、`ProofState`、`ProofTransition`、`ExpressionCandidate` 仅有类型预留 | 提议不可变上下文、局部假设、带出处的目标表达式、分支与步骤。状态引用上下文，目标允许未形式化 | 兄弟分支偷用临时假设、循环上下文、未解析表达式冒充已检查 |
| E3 局部语义和证据 | `LocalSymbol` 有内嵌形态，LocalAssumption、LocalReference、Evidence、OperationalProfile 的独立引用能力须分清。已有 span、约定、操作、条件和排除字段 | 逐项证明内嵌表达保留作用域、可引用性与历史。需要独立复用或审核者补稳定身份。补齐非原文证据的来源和失败见证 | 同一字母在不同域串义，证据只剩一句说明，未解析引用被当成依赖成立 |
| E3 跨域对齐 | `TheoryAdapter` 未开放。还需核对 LocalSymbol、共享实体作对齐源及跨理论约定变化 | 表达定义域、方向、前提、保留项和损失，限定允许的端点。不支持的方向给可读诊断 | 从形式级数反推任意点收敛，或用一个无条件的“相同”关系代替映射 |
| E4 推理 D、运输 T、宏 X | `Inference`、`Transport`、`Macro` 有枚举，尚无相应提案种类。原有契约倾向派生视图 | 提案要能表达多前提推理、变换和回程证据、可展开的招式及失败条件。逐项比较“底层步骤派生”和“独立可引用记录” | 把绑定当成运输、单向变换被静默反转、宏缺展开步骤或递归无终点 |
| E4 条件、引理与失败 | 守卫、反例、Debt、声明已有局部表达 | 检查可否指向具体步骤、失败前提、反例及补证。引理可复用声明，若身份或使用范围丢失需补写法 | 一个反例被错误推广到整条路线，局部缺证被误标为命题错误 |

**E0 还须逐项归类的系统对象**　SourceWork、SourceEdition、SourceArtifact、IngestionRequest、IngestionResult、ConversionRun、DocumentIndex、RegionCandidate、MapBuildUnit、BoundaryIssue、ParseIssue、QualityReport。建议由摄取、解析和检查流程产生，提案负责精确引用并报告缺失。正式计算产物、FormalArtifact、TrustRecord 和人工决定保留各自签发权。若其中有需要用户建模的核心节点，须加回上表并指定写法。禁止 Agent 伪造导入、用户自评或验证状态。

**裁决方法**　每个候选标记为“独立条目 / 可定位的内嵌字段 / 可追溯派生 / 系统签发”之一，并附理由、有效请求、无效请求、读回路径和负责人结论。核心节点若选内嵌或派生，须展示可独立定位、追溯和修订的等价路径并经负责人确认。未决项保持打开。不要先注册一批空类型再补语义。

<a id="coverage-tests"></a>
## 4. 测试与分工

- **旧数据**　重放 [Fibonacci 双教材](../../fixtures/emir/fibonacci-two-books/) 和[母函数双教材](../../fixtures/emir/generating-functions-two-books/)，核对旧载荷、跨书编号和表示绑定。已有 [Desktop 测试](../../apps/mathscape-desktop/src/change_sets.rs) 可作入口。
- **新路线**　给出 $a_0=1,\ a_{n+1}=2a_n$。同一提案描述数列、形式级数、递推到 $(1-2x)A=1$ 的推导、系数回程、收敛条件与例外。拒绝“可在 $x=1$ 代值求和”，仍可保留形式推导。另加第二个递推实例后再评估方法升格。
- **分支**　以 $ax=b$ 的 $a=0$ 与 $a\ne0$ 路线测试局部状态、表达式与多前提推理。只在非零分支允许除法。遗漏条件必须可定位到一步。缺少证书与结构非法分开呈现。
- **一致性**　同一请求重放、并发旧修订、跨提案依赖、部分拒绝、系统拆分后再编辑、旧库迁移、重启检索和透镜回链都需断言。新增种类同步核查 [审核原子](../../crates/mathscape-orchestrator/src/review_atoms.rs)、前端标签、读工具、Skill 与 schema 指纹。

E 只定义正式数学对象及写读链。共建草图由 C 管，提案决定由 R3/R4 管。共享 [语义契约](../semantic-write-contract.md) 与工具 schema 的改动串行合入。E1 中依赖证明状态的部分等 E2，共享方法引用展开路线的部分等 E4，避免半成品被算入覆盖。
