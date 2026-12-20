# 以问题为锚的学习地图：问题对象、学习模式、演绎回执与细粒度审核 v0.1

状态：讨论定稿的提案草案（2026-12-09）。切片 1–4（逐条对照与自包含审核项、问题对象与 `serves`、演绎回执、审核原子与条目级接受/拒绝及系统拆分）已实现，切片 5–6 未实现。本文承接 [Phase2 写契约](../phase2-write-contract.md)、[语义写契约](../semantic-write-contract.md) 与 [手稿费曼演绎提案](ink-feynman-alignment-and-external-ingest-v0.1.md)；EMIR / RDTX 上位规范见 `docs/rdtx/`。

---

## 1. 背景：扩图与理解被生硬地绑在一起

Mathscape 的定位是**学习笔记系统**：Agent 不替人思考，而是帮人构建心智模型，以及可复习、可研究的结构。地图记载客观载体（来源层）与语义对象（共享层），并关联到对用户最重要的东西——**问题本身**。

过去的默认假设是"EMIR 能清楚表达数学构造的巧思，所以把材料扩进 EMIR 就能帮人理解"。沙箱 `sbx-20261101T235040-bc83e994` 的记录（用 `scripts/inspect-sandbox.py` 只读复盘）说明这条假设缺了一环：系统没有为"理解 / 问题"本身建模。

### 1.1 案例一：按对象类型扩图（`change-set/a8cdc8ba…` v2，定理 8，仍待审）

对话 d7 中的请求依次是：问能否创建表示核、约定卡、guards；请 Agent 找"适合提出这些对象"的定理；再围绕定理 8 发起提案。挑选数学内容的标准变成了"能把对象槽位填满"，结果是：

- 伪分支：原文定理 8 只讲齐次递推，共享对象却被扩成齐次 / 非齐次两个分支。非齐次分支的"结论"是"定理 8 的分式不能直接使用；需先移出自由项"，这是操作提示，不是数学命题，而且同一情形还写进了 `exclusions`。
- 定理的核心被书内编号挡住：$b_j$ "由关系 (83) 确定"，前提是"满足关系 (80)"。理解所需的三点都没有写出：
  1. 令 $Q=1-c_1x-\dots-c_kx^k$，$Qf$ 在 $n\ge k$ 处的系数被递推消为 0，于是 $b_j=a_j-\sum_{i=1}^{j}c_ia_{j-i}$；
  2. $Q(0)=1$，所以 $Q$ 在形式幂级数中可逆，不需要任何收敛条件；
  3. 反方向（$P/Q$ 的系数满足递推）也成立，这才是可重建的表示对应。
- 表示层放错位置：rationale 要建"两种表示之间的表示核"，但"之间"的关系是运输 T；表示核被窄绑到新建的概念上，没有连到已有的"母函数"概念和第二章的形式幂级数约定卡。`symbol_map` 的目标表达式写成了名词"特征多项式"。
- 这份提案的 Debt 为 0。

确定性校验只给了 info 级提示，上面这些都没被拦下。第二天这些错误被写进了 skill v0.8.0（commit `e73c608`）的禁令。修正落到了开发者的全局规则里，笔记拥有者在自己的地图上没有可执行的决定：只能整批接受（错误一并入图）或整批丢弃（可用的来源单元、引文、概念卡一并丢失）。

### 1.2 案例二：学习者审核不了自己还不懂的结构（习题 8）

- 11-11，用户明说"尚未学习解这道题所需的基本知识"。Agent 把第一章习题 8（$\sum\frac{1}{k+1}C_n^k=\frac{2^{n+1}-1}{n+1}$）误认作第五章第 8 题（数字和计数），建出 57 项提案，被整批接受。
- 11-14 又基于同一误认建出 18 项提案（`8f0c3344` v2）：题型的 `task` 是数字和问题，引用的证据却是那道恒等式的原文。同样被整批接受。
- 11-23，用户亲手解题时才发现题目不对，相隔 12 天。纠错用了 3 个提案，还额外放开了书内关系的退役（语义写契约 S4.4，2026-11-23 改定）。

审核者正是"还不懂的人"。要求学习者判断"这批结构对不对"，这次审核注定流于形式。但学习者**能**核对"断言 ↔ 原文"是否对得上：题型的任务和它引用的原文摆在一起，一眼就能看出不是同一道题。

### 1.3 案例三：理解留在对话里

d5 中最有价值的是对话：用户问形式幂级数的等号与除法"不太像数学"，Agent 解释了逐系数相等，以及"分析 → 形式"是遗忘、"形式 → 分析"是带条件的运输。进入地图的只剩约定卡上的一行"相等 = 逐系数"。而这个困惑恰好是定理 8 成立的关键（$Q(0)=1$ 可逆），定理 8 提案却与它毫无连接。地图里最接近"理解"的对象是 d5 挂在手稿上的三笔"阅读账"，这里 Debt 被借来充当学习任务。

### 1.4 问题陈述

1. **单位不一致**：扩图以对象类型（R / DS / guards / alignment）为单位，理解以"一个问题被回答、一个困惑被消解"为单位。提案不声明自己服务于哪个问题，审核无从判断它是否推进了理解。
2. **审核问错了问题**：现在问的是"结构是否正确"，学习者答不了；他能答的是"它和原文对得上吗""它回答了我的问题吗"。
3. **决策权被架空**：只能整批接受或丢弃，意见要经 Agent 转述。改正还要为 R5 付代价（被替换提案的依赖者一律转 blocked），修正最终回流到开发者的全局规则。

---

## 2. 问题对象 Inquiry（学习者层 S4 的一等对象）

### 2.1 决定

用户的问题建成**学习者层（RDTX S4）的一等对象 Inquiry**，归用户所有；EMIR 共享层（S0–S3）保持客观。提案和地图对象通过 `serves` 指向 Inquiry。两者都需要：`serves` 必须有一个持久、可演化的目标，否则只能指向对话消息，而 transcript 与沙箱耦合，线程可能被重建或降级。

为什么不放进 EMIR 共享层：

- 共享对象面向跨材料、跨用户复用（EMIR 不变量 9–13）。"我为什么卡在这里"是个人状态，放进去会污染共享层。
- 生命周期不同：问题会快速细化、拆分、搁置、解决，不需要 TrustRecord、对齐状态和 change_set 审核。用户每改一次问题都要走提案审核，这与"笔记"相悖。
- 已有先例：NoteLink（`crates/mathscape-store-sqlite/src/ink_link.rs`，角色含 attempt / question / study，注明"不触碰 map_objects"）、`study_marks` sidecar、PendingQuestion，都是"用户层侧车 + 指向地图"的模式。RDTX 规范 §19.6 / §20 也把学习者差异放在视图层，只是缺少"问题模型"。

### 2.2 最小形状（候选）

```jsonc
Inquiry {
  "inquiry_id": "…",
  "created_by": "user | agent_draft",          // Agent 草稿须用户确认后才生效
  "text": "用户原话，不改写",
  "refined": { "text": "协商后的精确问法", "agreed_at": "…" } | null,
  "mode": "mastery | unblock | perspective",    // 主模式，见 §3
  "mode_history": [ { "mode": "…", "at": "…" } ],
  "anchors": [ /* InkLinkTarget：来源对象 / Markdown 范围 / 手稿 */ ],
  "parent": "inquiry_id | null",                // 子问题 = 惰性路线图节点（§5）
  "status": "open | narrowed | answered | dormant | dropped",
  "assumed_known": [ { "ref": "object_id | text", "how": "probe_passed | user_declared | skipped", "at": "…" } ],
  "receipts": [ /* 演绎回执，见 §4 */ ],
  "resolution": { "summary_by_user": "…", "key_objects": ["map id"] } | null
}
```

- 写入方：用户在 Desktop 直接写。Agent 只能起草 `refined` 和子问题（经 `user.ask` 确认），不能改用户原话，也不能把问题标为 answered。
- 存储：独立侧车表（与 `ink_note_links`、`study_marks` 同类），不进 `map_objects`，不产生地图 revision。

### 2.3 `serves`

- `propose_changes` 新增字段 `serves: ["<inquiry_id>"] | "exploration"`。纯探索（例如测试工具能力）显式写 `exploration`，这样的提案合法，但审核页会标出"未服务任何问题"。
- 审核页顶部显示"这份提案要回答：…"（Inquiry 原话 + 精确问法）。
- 地图对象通过"所属的已接受 change set → serves"反查，不在对象 payload 中复制一份。
- 学习视图可以按 Inquiry 过滤地图："为了这个问题，我建了 / 读了哪些东西"。已实现为视图层的「地图透镜」（2026-12-10，见 §7.3）；问题本身仍不进地图。

### 2.4 问题演化模型与两层子问题语义（2026-12-17 修订，D20–D22）

真实使用中（例如先挂整个工程仓库并提出笼统总目标，再逐步明确具体理论卡点），旧草案同时并列 `mode_history`、`status: narrowed`、`refined_text` 与隐形 `parent_id`，会导致语义重叠与界面困惑。修订后把「问题如何变化」正交化为**两种清晰动作 + 一套两层父子语义**：

1. **两种正交的演化动作（1 → 1 收敛 vs 1 → N 拆解）**：
   - **收敛重述（Refine，`refined_text`，1 → 1）**：依然是这同一个问题，只是聊清楚后收束成一句更具体的「聚焦问法」；用户原话 `text` 永久保留作底注，共享全部挂载目录、资料区与回执。
   - **拆分子问题（Decompose，`parent_id`，1 → N）**：原问题是项目级/主题级总问题，拆成若干独立研究节点，**每个子问题拥有各自独立的主模式、提案、回执与结项标准**。层级严格限制为 **两层（总问题 → 子问题）**：禁止在子问题下再建孙问题，也不允许已有子问题的总问题再被挂成别人的子问题，防止退化为复杂任务树。
2. **UI 与生命周期瘦身**：
   - **退场 `mode_history` 展示**：主模式降级为当前轮次生效的协作深度开关；界面不再展示逐次点击的分段切换流水（数据库列静默保留兼容旧库）。
   - **退场 `narrowed`（已收窄）日常状态按钮**：生命周期状态收敛为 `进行中 (open) / 搁置 (dormant) / 已理解 (answered) / 放弃 (dropped)`（历史库里的 `narrowed` 仍可兼容读取，切走后不再出现）。收敛由「聚焦问法」表达，拆解由「子问题」表达。
3. **子问题的完整运行语义**：
   - **双层聚焦**：既可聚焦**父问题**（摸底、总览、路线规划与跨模块串联），也可聚焦具体**子问题**（日常攻坚）。聚焦子问题时，聚焦胶囊带轻量面包屑（`父问题简名 / 子问题`），对话上下文 `mathscape.inquiry_focus`、取材 `curation_note` 与倾听 `mathscape.receipt_listen` 均附带轻量 `parent` 背景（`inquiry_id` / `text` / `refined_text`），同时严格遵循当前子问题的主模式与范围。
   - **只读资源向下继承**：聚焦或取材于子问题时，harness 的 `read_roots` 自动合并「子问题自身挂载 ∪ 父问题挂载」；`[mathscape.shelf]` 同时暴露父级共享导览（`parent_index_path` / `parent_premise_note` / 父级 `shelf/` 条目）与带 `inherited: true` 标记的父挂载目录；在子问题视图中对继承目录内的文件执行「冻结到问题资料区」，冻结副本归档进**该子问题自己的 `shelf/inq-<child>/...`**，无需重复挂载，也不可在子问题侧误删父挂载。
   - **地图透镜自然聚合**：在子问题上打开「地图透镜」只高亮该子问题服务的对象与回执覆盖；在父问题上打开「地图透镜」高亮 **父问题 ∪ 全部子问题** 的对象与回执覆盖并集。
   - **父问题进度与结项**：父问题在列表与详情中展示子问题进度（`已理解 / 总数`）。子问题仍须各自用用户自评 `understood` 的演绎回执结项；父问题既可用自己的 `understood` 回执结项，也可在**至少有一个已理解子问题**（其携带用户本人的 `understood` 回执）时直接填写可选的贯通总结并结项（仍严格维持 §4「只有用户自产回执算数，Agent 解释不算数」不变量）。

---

## 3. 学习模式：同一张地图，不同的扩图策略与完成标准

| | mastery（系统掌握） | unblock（卡壳解锁） | perspective（视角拓展） |
|---|---|---|---|
| 典型场景 | 学一门课，并用习题巩固 | 工程师卡在论文的某一步 | 用另一套理论解释工程问题 |
| 主要用到的 EMIR 部分 | 来源层结构、习题 → 题型、Debt 作为核对项 | 精确说法 + guards / exclusions + 假设 Debt（误用多出在前提上） | 表示核 + 运输 T + lost_information |
| 扩图策略 | 沿教材铺开，只在跨题复用时升格 | 只建通往卡点的最短闭包，其余搁置（dormant） | 只建两端表示、桥，以及桥上的损失 |
| 默认回执 | 独立做出 N 道题 | 能继续原推导，并说出所用定理的前提 | 讲清对应与损失，并在新例子上换一次表示 |
| 默认展开（RDTX L0/L1/L2） | L1 | L0，按需展开到 L1 | L0 + T 细节 |

- **混合**：每个 Inquiry 只有一个主模式，它决定扩图深度和 Agent 升格到哪一层。混合需求通过一组可自由组合的演绎回执来表达（例如 unblock 主模式 + 一道 mastery 式习题回执）。模式可以随时切换，切换记入 `mode_history`。
- EMIR 的帮助确实强依赖目标：mastery 场景下，完整的 R/D/T/X 大多是负担；unblock 和 perspective 场景下，guards、Debt 和 T 恰好是理解的关键。主模式取代"有什么对象类型就造什么"的扩图方式。
- 最高权重给数学理解：不变量见 §4。

---

## 4. 演绎回执：理解的结晶由用户产出、由用户认定

**原则**：只有当用户能完整地、甚至扩展地向一个倾听者阐述一块理论，他才真正掌握了它。Inquiry 要转为 answered，必须至少有一条用户自己产出的回执；只有 Agent 的解释不算。

```jsonc
Receipt {
  "receipt_id": "…",
  "kind": "explain_back | worked_example | exercise | essay | note | sage | lean | ink",
  "ref": "文本 / InkClip / ink span / artifact / scene id",
  "covers": ["map id"],              // 这份演绎覆盖了哪些对象（Agent 可建议，用户确认）
  "listener_feedback": "…" | null,  // Agent 作为倾听者的反馈：讲对的骨架 / 偏差 / 缺失前提（复用 feynman_align 姿态）
  "machine_checks": [ /* 可选：lean.check / sage.probe 回执，只作证据 */ ],
  "self_assessment": "understood | partly | not_yet",   // 只由用户填写
  "at": "…"
}
```

- 默认要求按主模式给出（见 §3 表），用户可以采纳默认值，也可以自行调整。
- Agent 是倾听者，不是认证者：它给反馈、指出缺口、建议覆盖了哪些对象，但"是否理解"只由用户决定。`lean.check` / `sage.probe` 通过只是证据，不等于理解。
- 演绎形式不限：自己构造一个例子、做一道习题、写短文向 Agent 阐述、写总结笔记、Sage / Lean 代码、手稿。
- 回执可以偿还"学习类"账目（目前借用 Debt 表达的阅读任务），也为日后的复习提供材料（未实现，见 §7.2）。

实现时的取舍（切片 3，D11–D15）：

- **冻结**：回执正文与来源在保存时冻结（文字、代码复制一份；手稿引用不可变快照）；想改就再记一条，自评与覆盖范围可改。
- **形式**：上面的 `kind` 实现为 `form`，Desktop 分四组：文字阐述（复述 / 短文 / 笔记）、例子或习题（自构例子 / 习题）、手稿、代码（Sage / Lean）。用户自己发过的对话消息可以一键存为复述回执。
- **倾听**：用户点「讲给小π听」才发起一轮（`feynman_align` 姿态），提交回执本身不触发 Agent。这一轮结束时由 Desktop 把小π的回复和它调用过的 `sage.probe` / `lean.check`（只记调用状态）复制进 `listener_feedback`，Agent 没有任何回执写权限。
- **机器检查可选**：只有回执含可运行代码或具体断言值得核验时才检查；理解层面的阐述不必检查。
- **门槛**：标为已理解（answered）需要至少一条自评 `understood` 的回执；按主模式给的默认要求只作提示。总结选填；已理解的问题可以重新打开，回执保留，状态变更记入 `status_history`。
- **覆盖范围**：`covers` 暂以「服务该问题的提案」为粒度，对象级覆盖等切片 4 的审核原子。2026-12-18 R3 起改为只覆盖已接受的地图对象并记下当时的 revision（`migrations/0035_receipt_object_covers.sql`，见[扩图流程 v0.2](expansion-flow-v0.2.md) §9 与决定 V1）；旧回执的整份提案覆盖原样保留，只能移除，不推断具体对象。

---

## 5. "沉睡知识"型学习者：惰性前沿、唤醒探针、桥接已知表示

有基础的工程师和数学爱好者，许多漏洞只是"在沉睡"，轻轻一碰就会被唤醒。他们常常跳过铺垫，直接要一条路线图。对应的手段：

1. **从目标反向求前沿，不正向铺路线**：从目标定理或习题出发，沿 `cites / applies_method / proves / uses_entities` 求依赖闭包，只物化最近的 2–3 个前沿节点作为子 Inquiry，其余记为 dormant（与架构文档的"惰性更新"一致）。
2. **唤醒探针**：每个前沿节点先给一个 1–2 分钟的小探针。通过就记入 `assumed_known: probe_passed` 并跳过；不通过才展开成阅读任务。首版复用 `user.ask`（选项或 `ink_requested` 手稿），给 `user.ask` 增加可选的 `purpose: "probe"` 与 `about: <object_id | inquiry_id>`，让结果可以归档进 Inquiry。需要时再考虑独立工具，并可配合 `sage.probe` 验算。
3. **桥接已知表示**：经验型学习者靠已有的表示学新理论，这正是 R/T 的强项。沙箱证据：用户自己想到用 $\int_0^1$ 和帕斯卡递推解习题 8（微积分知识被唤醒）；d5 的"分析 ↔ 形式幂级数"讨论也是同一模式。这些桥应作为运输候选记录下来，并关联到该 Inquiry。
4. **跳过要记账**：用户声明"跳过 / 我会"的前置条件记为 `assumed_known: skipped | user_declared`。之后出错时可以回溯到"这里和你跳过的 X 有关"，防止急于求成留下假理解。
5. **对照沙箱**：本来更好的做法是先用"原文 ↔ 结构"和用户确认目标题，再探针"$\int_0^1x^k\,dx=?$"与 $C_n^k$ 的基本恒等式，只展开没通过的部分；而不是先建 57 项知识网。

---

## 6. 细粒度审核与拥有者决策权

### 6.1 逐条对照（切片 1，已实现）

- 审核工作区右侧的语义对象面板新增"逐条对照：断言 ↔ 原文"。每条断言（前提、陈述、定义、任务、守卫、分支前提 / 结论、排除项、账的义务、约定、局部符号）左侧显示断言全文（KaTeX），右侧显示**它自己** `evidence_spans` 引用的原文摘录（后端已核对的锚点）；分支前提没有单独证据时，回退到分支的证据。
- 实现：`frontend/src/semantic/claims.ts`（纯模型）、`frontend/src/semantic/semantic-diff.ts` 的 `renderClaimEvidence`，覆盖共享对象、一笔账、约定卡。对齐线和表示绑定沿用已有的左右并排面板。
- 回归：`frontend/tests/unit/semantic-claims.spec.ts` 复现 a8cdc8（伪分支与它引用的说明段并排）和 8f0c3344（题型任务与它引用的另一道题原文并排）。

### 6.2 把 skill 禁令变成可定位的审核项（切片 1，已实现）

开发者沉淀进 skill 的规则，同时变成每位笔记拥有者都能看到的、定位到具体条目的确定性提示（只是审核项，不阻塞）。详细规则见[语义写契约](../semantic-write-contract.md) §S5.2：

| 码 | 规则 | 位置 |
|---|---|---|
| `warn: book_local_numbering` | 共享对象 declaration / problem_schema 的结构化文本，或表示核的 carrier / operations / invariants_and_domain 中，出现裸括号编号 `(83)` / `（80）`（排除函数参数与上标），或"定理 8 / 式 3 / Theorem 2" | `mathscape-orchestrator::semantic_plan::review_items` |
| `warn: branch_conclusion_without_formula` | declaration 的分支结论里没有数学式 | 同上 |
| `warn: target_expr_not_math` | 表示绑定的 `target_expr` 里没有数学式 | 同上 |
| `info: section_anchor_not_heading` | 本提案新建的 section 单元，其本提案新建的原文片段都不是 Markdown 标题 | `mathscape-mcp::tools::propose::section_anchor_diagnostics` |

对 a8cdc8 v2 重新校验，会得到全部四类提示（单测 `theorem8_proposal_surfaces_self_containment_review_items`、`section_unit_anchored_on_body_text_gets_review_item`）。

### 6.3 后续切片（未实现）

1. **审核原子与条目级接受 / 拒绝**（用户已同意解锁 P2 决策 4 的"change_set 内不拆分"）：
   - 服务端从编译后的操作派生审核原子：span 并入引用它的原子，原子内依赖即 `$new:` 引用图；
   - 勾选双向闭包，复用 `proposal-model.ts` 中 `select / deselect` 的算法；
   - 部分接受后，剩余条目原样拆成同一 change_set 的新 version（作者 `system:split`，id 不变），R5 为"内容不变的系统拆分"开例外，依赖自动改指；
   - 拒绝时预览本 version 内依赖者，可附理由码。
2. **用户直接修改暂存条目**：Desktop 命令生成用户署名的新 version，走同一个 propose 校验器。只改 S4.3 白名单字段时，依赖者保持 staged；改身份字段（仅限尚未接受的 create）时，依赖者转 blocked。
3. **决定回传**：下一轮注入 `mathscape.review_delta`，结构化列出逐项决定、理由和用户修改的前后差异。skill 规定用户修改具有权威性，Agent 推翻前必须 `user.ask`。
4. **所有权留痕**：决定行区分"照提案接受 / 修改后接受 / 批量接受（未逐项打开） / 拒绝"，地图对象显示"由你确认 / 由你修改 / 批量接受"。

---

## 7. 切片与顺序

| 切片 | 内容 | 状态 |
|---|---|---|
| 1 | 逐条对照面板 + 四类自包含审核项（§6.1–§6.2） | 已实现（2026-12-09） |
| 2 | Inquiry 侧车表 + Desktop 编辑 + `propose_changes.serves` + 审核页标题 + skill 规则（主模式决定扩图深度）+ 探索记录 | 已实现（2026-12-09，见 §7.1） |
| 3 | 演绎回执（§4）：Desktop 录入、Agent 倾听反馈（复用 `feynman_align`）、用户自评 | 已实现（2026-12-10，见 §7.2） |
| 4 | 审核原子 + 条目级接受 / 拒绝 + 系统拆分（§6.3 第 1 项） | 已实现（2026-12-14，见 §7.4） |
| 5 | 用户修改暂存条目 + `review_delta` + 所有权留痕（§6.3 第 2、3、4 项，R4） | 已实现（2026-12-20，见 §7.5） |
| 6 | 惰性前沿 + 唤醒探针（`user.ask` 的 `purpose: probe`）+ assumed_known（§5） | 待做 |

---

### 7.1 切片 2 实现记录

- 存储：`migrations/0029_inquiries.sql`（schema 29）新增 `inquiries`（用户原话、精确问法、主模式、状态、父问题、锚点、模式历史）与 `inquiry_links`（change set ↔ 问题；`inquiry_id IS NULL` 即探索记录；`origin` 区分 `proposal` 与用户挂接 `user`）。`crates/mathscape-store-sqlite/src/inquiries.rs`；保存提案版本时在同一事务内按 `serves` 替换 `proposal` 链接。`answered` 暂被拒绝，等切片 3 的演绎回执。
- MCP（`mathscape-mcp/25`）：只读 `inquiry.list`；`propose_changes.serves`（`unknown_inquiry` 阻塞，`inquiry_dropped` / `serves_unspecified` 提示）。
- Desktop：`list_inquiries` / `create_inquiry` / `update_inquiry` / `attach_change_set_to_inquiry` / `detach_change_set_from_inquiry`（`apps/mathscape-desktop/src/inquiries.rs`，可指定沙箱调查）；审核队列每项带 `serves`。
- 前端：对话侧栏工具栏下方内嵌展开的「我的问题」面板（记下问题、改主模式 / 状态 / 精确问法、把探索记录挂到聚焦问题；Esc 收起、Enter 记下，遵循「减少动效」）；记下或选中的问题以「聚焦」胶囊出现在输入框上方，随每条消息以 `mathscape.inquiry_focus` 注入 turn context（`sandbox_send_message.inquiry_id`）；审核页顶部显示「这份提案要回答：…」或探索提示。
- skill v0.9.0 §4.4：先读问题、写 `serves`、按主模式决定扩图深度、问题只属于用户。

### 7.2 切片 3 实现记录

- 存储：`migrations/0030_inquiry_receipts.sql`（schema 30）新增 `inquiry_receipts`（`form`、冻结的 `body` 与 `source`、`covers`、`self_assessment`、`listener_feedback`、`withdrawn_at`），`inquiries` 增加 `status_history_json` 与 `resolution_json`。`crates/mathscape-store-sqlite/src/inquiry_receipts.rs`；`resolve_inquiry` 要求有自评 `understood` 的在用回执，已理解问题的最后一条此类回执在重新打开前不能撤回或降级。
- Desktop：`create_inquiry_receipt` / `update_inquiry_receipt` / `withdraw_inquiry_receipt` / `resolve_inquiry`（手稿回执的标题与快照名由 Desktop 从库里取）；`sandbox_listen_receipt` 在当前对话里发起倾听一轮，turn context 为 `mathscape.receipt_listen`（`posture: feynman_align`、`listener_rule`、按主模式的 `mode_focus`、`machine_check_rule`），回合完成时 `receipt_listen.rs` 把回复与检查调用写回回执。
- MCP（`mathscape-mcp/26`）：`inquiry.list` 每个问题附带在用回执（正文摘录、自评、覆盖的提案、倾听轮数）与 `resolution`，仍只读。
- 前端：问题详情里的「演绎回执」区（按主模式的默认要求提示、回执卡片、自评、覆盖的提案、讲给小π听、倾听反馈与机器检查、新增回执表单、标为已理解 / 重新打开）；对话里自己的消息悬停可「存为回执」（需聚焦问题）。
- skill v0.9.5 §4.5：按回执决定扩图；倾听轮只倾听、不认证、不提案；机器检查可选。
- 未做：用回执偿还"学习类"账目（涉及地图写入与写契约）；手稿圈选菜单里的「存为回执」入口（目前从快照选择）。对象级覆盖已由 R3 完成，见上文“覆盖范围”。

### 7.3 聚焦随所有轮次、模式释义与地图透镜（2026-12-10）

- 聚焦：Desktop 按沙箱会话记住输入框上方聚焦的问题（`sandbox_set_inquiry_focus`），普通消息、`user.ask` 回答和手稿「发给小π」（含平板提交）都带 `mathscape.inquiry_focus`；「讲给小π听」带回执所属的问题。
- 模式释义：记下问题时只显示所选主模式的说明。
- 地图透镜：问题详情的「在地图上查看」或聚焦胶囊上的「地图」，让地图只突出服务该问题的提案所建、所改、所退役的对象（暂存对象沿用其 id）与问题锚定的地图对象，加 1 跳关系上下文；回执覆盖的提案对象加双线边框。地图上方的透镜条显示问题、在图对象数与回执覆盖数，可退出。纯视图层，复用审核联动的聚焦范围计算（`computeDomainMapScope`），不写地图。
- "读过的对象"（Agent 在问题聚焦轮次里查阅过的对象）暂不纳入透镜。

### 7.4 切片 4 实现记录（2026-12-14）

- 领域编排（`crates/mathscape-orchestrator/src/review_atoms.rs`）：纯函数从提案版本派生 `ReviewAtom`（每个非 `source_span` 对象与关系各为一条审核原子，附带版本内 `depends_on`、`attached_spans`、归属到该条目或其附带 span 的 `warning_codes`、`low_risk` 与按 D19 计算的 `default_selected`）；`select_closure` / `reject_closure`（D17）计算双向与拒绝闭包；`plan_partial_accept` / `plan_partial_reject` 提取子集编译操作并生成 `v + 1`（`proposed_by = "system:split"`），在部分接受时自动把剩余条目中指向已接受条目及已接受 span 的 `$new:<ref>` 改写为对应稳定 ID，同时过滤跨提案依赖、诊断与债务。
- 存储事务（`crates/mathscape-store-sqlite/src/proposals.rs`）：新增 `accept_change_set_items` 与 `reject_change_set_items`，在单个 `BEGIN IMMEDIATE` 事务内完成地图补丁写入、原版本 `accepted`/`discarded` 状态与结构化条目决定落盘、插入 `v + 1` 并推进 `active_version`，以及按 D16 R5 例外重指向下游待审提案的 `change_set_dependencies`（指向已接受对象的保留在已接受的 `v`，指向剩余对象的无痛改指 `v + 1` 而不会误标 `blocked`；部分拒绝时，仅依赖幸存对象的下游提案自动改指 `v + 1`，依赖被拒绝对象的下游提案按 `cascade_external` 连带丢弃或转为 `blocked`）。无需新增数据库迁移，`inquiry_links` 因挂在 `change_set_id` 上自动跨拆分保留。
- Desktop 命令（`apps/mathscape-desktop/src/change_sets.rs`）：队列视图新增 `atoms` 字段（历史版本附带 `proposedBy` / `decision`）；新增 `plan_change_set_items` / `accept_change_set_items` / `reject_change_set_items` 三个 Tauri 命令。所选子集不引用未审批上游提案时可直接接受，引用到未审批上游时显式报 `missing_upstream` 并拒绝静默代用户接受上游提案。
- 前端审核页与批量审核（`frontend/src/review/`）：`proposal-model.ts` 新增客户端对称派生与闭环选择函数，并按 D19 更新 `BatchReview` 默认勾选策略（含语义层/表示层或警告的提案默认不勾选并标提示）；`workspace.ts` 在总览（来源单元、节点关系、语义层卡片）、单元页与关系页同步提供逐条勾选、依赖联动、「仅选低风险 / 全选 / 清空」、实时子集影响预览与拆分提示，以及 D17 条目级拒绝确认（预览本版本连带拒绝条目、下游受影响提案与可选拒绝理由），部分接受或拒绝后平滑留在拆分出的 `v + 1`。

### 7.5 切片 5 实现记录（2026-12-20，R4）

- 修订分类与拆分继承（`crates/mathscape-orchestrator/src/review_atoms.rs`）：新增 `USER_AMEND_ACTOR = "user:amend"`、`AmendedFieldDiff`、`ItemAmendmentSummary`、`classify_item_amendment`、`apply_item_amendment_to_proposal` 与 `merge_user_amendments`，覆盖全部 18 类可写对象的 S4.3 / 来源层白名单字段与身份字段判定（禁止修改 `retire` 与 `source_span`，`edit` 仅允许白名单字段，仅未接受 `create` 允许修改身份字段）；连续修改保留原始 Agent `before` 值，`build_split_version` 在部分接受/拒绝拆分时保留仍在余项中的 `user_amendments`。
- 存储与所有权留痕（`crates/mathscape-store-sqlite/src/proposals.rs`，零 SQLite 迁移，保持 schema `0035`）：新增 `amend_change_set_version`，校验通过后落盘 `proposed_by = "user:amend"` 的 `v + 1` 并推进 `active_version`——仅改白名单字段时全部下游待审依赖无痛改指 `v + 1` 并保持 `staged`，改身份字段时仅将引用被改对象 ID 的下游待审提案标为 `blocked`（`dependency_identity_amended`，传递依赖标 `dependency_blocked`），未引用该对象的下游继续跟进 `v + 1`。所有决定路径在 `change_set_decisions.receipt_json` 与 `result["decision"]` 写入四种归属模式（`accepted_as_proposed` / `accepted_with_amendment` / `batch_accepted` / `rejected`）与 `object_provenance`，新增 `map_object_ownership` / `change_set_decisions_since` / `user_amended_accepted_objects` 查询（不提升 `Trust`）。
- 共享校验器与 D18 软警告（`crates/mathscape-mcp/src/tools/propose.rs`，保持 `mathscape-mcp/33` 工具表与指纹不变）：抽取 `evaluate_proposal` 与公开 `validate_proposal_amendment` 让用户直接修改走完全一致的校验/编译/规划链路；新增 `user_amendment_override_diagnostics`，在 Agent `supersedes` 丢弃/改写用户修改字段，或对已接受且含用户修改的对象提交触及该字段的 `edit` / `retire` 时发出 `warn: overrides_user_amendment`（改无关字段不误报）。
- Desktop 命令、增量 `review_delta` 与 Skill（`apps/mathscape-desktop/src/{change_sets,review_delta,sandbox_dialogue,semantic,map_edit}.rs`、`skills/mathscape-worknet/SKILL.md` v0.10.16、`docs/semantic-write-contract.md` §S19）：新增 `preview_amend_change_set_item` / `amend_change_set_item` 命令及 `accept_change_set_batch.batch_mode` 区分逐条/单提案确认与批量接受；`review_delta.rs` 在下一轮非倾听对话自动注入 `mathscape.review_delta`（按线程 JSON 水位游标增量分页去重、仅在轮次成功后推进游标；新建对话线程自动跳过建线前已归档的历史决定，保留仍待审的 `user:amend` 与建线后的新决定；无新决定或待审用户修改时零注入）；语义对象与来源对象详情返回 `ownership`；skill 明确 D18 纪律（推翻用户修改前须先 `user.ask`）。
- 前端审核编辑器与归属徽章（`frontend/src/review/{amend-dialog,workspace,proposal-model,change-sets}.ts`、`frontend/src/semantic/{detail,labels}.ts`、`frontend/src/inspector/inspector-controller.ts`）：暂存条目提供「修改」入口与「常用字段 / 高级 JSON」双模弹窗，支持实时校验预览、字段 diff 与下游影响提示，保存后无缝切换至 `user:amend` 新版本并标「由你修改」；总览突出展示 `overrides_user_amendment` 警告横幅；主地图 Inspector 对已接受的语义对象与来源对象展示「由你确认 / 由你修改（含修改字段）/ 批量接受」归属徽章。

## 8. 决定记录（用户 2026-12-09 / 2026-12-14）

| # | 事项 | 决定 |
|---|---|---|
| D1 | 扩图单位与理解单位不一致是根本问题 | 认同 |
| D2 | 问题对象的形态 | 学习者层一等对象 Inquiry + `serves` 连接；EMIR 共享层保持客观 |
| D3 | 学习目标 | 三种模式（mastery / unblock / perspective），数学理解权重最高 |
| D4 | 混合模式 | 单一主模式 + 可组合的演绎回执；模式可切换并留下记录 |
| D5 | 回执要求 | 按模式给默认值，用户可以采纳或调整；是否理解由用户认定 |
| D6 | 唤醒探针 | 首版复用 `user.ask` + 手稿，必要时再做独立工具 |
| D7 | 审核粒度 | 解锁"change_set 内不拆分"，允许条目级接受；允许用户直接修改暂存条目 |
| D8 | 第一轮落地 | 本提案 + 切片 1 |
| D9 | EMIR-PB 预置网络 | 本提案暂不涉及 |
| D10 | `serves: "exploration"` 的去向 | 在问题侧留探索记录，用户可之后挂到问题上 |
| D11 | 回执的版本（2026-12-10） | 保存时冻结正文与来源；改动记成新回执 |
| D12 | 第一版回执形式 | 文字阐述 / 例子或习题 / 手稿 / 代码四组；对话消息可直接存为回执 |
| D13 | 倾听方式 | 复用 `feynman_align`，用户主动点「讲给小π听」才发起；回复由 Desktop 复制进回执 |
| D14 | 机器检查 | 可选；理解层面的阐述不必检查，结果只算证据 |
| D15 | 已理解的门槛 | 至少一条自评「已理解」的回执；默认要求只作提示；总结选填；可重新打开并保留历史 |
| D16 | 部分接受后剩余条目的处理（2026-12-14） | 系统自动把剩余条目拆分为同一 `change_set_id` 的 `v + 1`（`proposed_by = "system:split"`），保留 `local_ref` 与稳定 ID，改写指向已接受条目的 `$new:` 引用；适用 R5 例外，下游暂存提案自动重指向而不转为 `blocked` |
| D17 | 拒绝条目时本 version 内依赖者的处理（2026-12-14） | 预览本版本内传递依赖者并默认一并拒绝（可附带拒绝理由），不留悬空片段；跨提案下游按是否连带丢弃处理 |
| D18 | "尊重用户修改"的约束强度（2026-12-14，切片 5 生效） | 服务端软警告（`warn: overrides_user_amendment`）+ skill 纪律（推翻用户修改前须 `user.ask`） |
| D19 | 批量/单提案默认勾选策略（2026-12-14） | 仅默认勾选无 `warn` 诊断的低风险来源层条目（`source_unit` / `source_relation`，不含 `retire`）；语义层、表示层及携带 `warn` 的条目默认不勾选，由用户显式审阅确认 |
| D20 | 问题演化模型与两层子问题上限（2026-12-17） | 将「问题变化」正交化为「收敛重述（`refined_text`，1→1）」与「拆分子问题（`parent_id`，1→N，各自独立主模式）」，强制限制两层（总问题 → 子问题，禁止孙问题与已有子问题者再降级） |
| D21 | 子问题聚焦、只读继承与父级透镜聚合（2026-12-17） | 父子均可聚焦；聚焦子问题时自动附带 `parent` 背景并向下继承父问题的只读 `mounted_roots` 与共享 `shelf/` 导览（冻结落入子问题自身 `shelf/`）；父问题地图透镜聚合父与全部子问题的并集 |
| D22 | 界面瘦身与父问题结项语义（2026-12-17） | 移除 UI 中 `mode_history` 点击流水展示与日常 `已收窄` 状态按钮（保留 DB 兼容）；父问题允许由其已理解子问题的用户自评回执支撑直接结项（可选填贯通总结） |

## 9. 待决

切片 4–5 开工前的 4 项待决已于 2026-12-14 拍板并记入 §8（D16–D19）。剩余探索项（切片 6 唤醒探针与惰性前沿的具体交互细节）留待切片 5 回归后决定。
