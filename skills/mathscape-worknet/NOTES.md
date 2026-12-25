# Mathscape 数学地图 skill v0.6 修订说明

## 本次目标

把原来的研究员操作手册改成 Agent 第一次收到也能读懂的工作协议：先解释 EMIR/RDTX 在 Mathscape 中解决什么问题，再给 S1–S5 的动作、工具边界和停手条件。

## 本次改动

- `SKILL.md` 增加 EMIR、来源层、语义层、R/D/T/X、Debt、guard、lemma 和 evidence 的白话解释；
- 修正“先写完整对象卡再读来源”的顺序冲突：先写临时目标，S1 读现状，随后形成 S2 对象卡；
- 明确 S1/S2 可合并只表示合并提案边界，不表示跳过任一职责；
- 加入 `reference-index.md`，为 EMIR、RDTX、Phase2、T04/T08/T12/T18 和小黄完整报告提供逻辑 id、路径和版本说明；
- 将 `rdtx_try.md` 及 T04/T08/T12/T18 的对象卡、工作网副本纳入 `references/`，skill 单独分发时仍能解析这些案例；
- 加入 `runtime-capabilities.md`，明确已实现、只有契约和假定工具，不允许调用不存在的语义 API；
- 收紧 workspace 引用：必须由宿主提供 `workspace_root`，`docs/` 与其中的 `docs/proposals/` 按索引和层级解释，缺失或版本不明时显式标记 unavailable；
- 加入 `run-state-template.md`，让 Agent 可以在中断后恢复工作，并区分 pending、blocked、partial、待核和不可判定；
- `reader-primer.md` 改为第一次接触也能读的白话入门，并用 T04/T08/T12/T18 解释 R/D/T/X；
- 保留 `creation-rules.md` 和 `checks-i1-i7.md` 作为详细规则，不把它们写成已经实现的接口。

## 这份 skill 的定位

它是数学地图构建的流程 skill，不是 EMIR 数据库 Schema，不是数学认证器，也不是语义层 MCP 工具的实现。它可以指导 Agent 产生来源提案、对象卡、工作网草案和检查报告；正式图写入仍受 Phase2 用户接受管线约束。

## 当前已知边界

- `propose_changes`、`get_change_set`、`user.ask` 是否可用必须以本轮实际挂载的工具列表为准；
- `artifact.stage` 只能保存受控文本快照，不会自动登记地图；
- `emir.upsert_*`、`rdtx.upsert_*` 等仍是契约草案；
- RDTX 规范仍是 `0.1.0-draft`，EMIR 是 `0.2-experimental`；
- criteria v0.5.1 的相对稳定声明不等于所有对象完成验收；T04/T08/T12/T18 只是案例，不是自动证书；
- T12 α/β 正式等价尚未登记，T1 外部端点仍 partial·待核，阅读包中的链接缺口见 `LINK-AUDIT.md`。

## 使用顺序

1. 先读 `SKILL.md`；
2. 再读 `references/reader-primer.md` 和 `references/reference-index.md`；
3. 按本轮目标读取正式规范或案例；
4. 读取 `references/runtime-capabilities.md` 并核对本轮实际挂载的工具列表；
5. 创建 `worknet_run` 后再开始 S1。

## 仓库版变更（v0.6.1）

- 纳入 Mathscape 仓库 `skills/mathscape-worknet/` 做版本管理；frontmatter 增加 `name`、`description`、`metadata.version`、`metadata.tool_schema_version`，供 Codex skill 加载器识别。
- 不再要求“调用 `tools/list`”：那是 MCP 协议方法，Agent 只需查看本轮挂载的工具。
- `references/runtime-capabilities.md` 增加「Mathscape 沙箱运行时」一节，写明沙箱当前挂载的工具、scratch 写入边界和 Lean 草稿检查方式。
- 工具名与仓库中的 MCP 工具表由测试 `skill_pack` 校验，改工具或改 skill 时两边需要同步。

## 仓库版变更（v0.8.0）

- 对齐 `mathscape-mcp/21`（Stage 2：S2 完整 + S3 前半），在 `SKILL.md` §4.1–§4.3 与 `references/creation-rules.md` 中补齐内聚多分支/守卫/排除边界（`guards`、`guard_partition`、`branches`、`exclusions`、`target_branches`）、约定卡局部符号表（`local_symbols`）、表示核（`representation_core`）与表示绑定（`representation_binding`）的完整建模规范。
- 吸收沙箱实测典型反例：明确 `proposed_objects` 与 `proposed_relations` 槽位边界、禁止把过程性不适用提示写成 `branches`、禁止在共享对象内残留单书公式编号、规范 `symbol_map` 的数学目标表达式与跨解析快照章节父链处理。

## 仓库版变更（v0.8.5）

- 审核项码表补充四个不阻塞的自包含提示（见 `docs/semantic-write-contract.md` §S5.2、`docs/proposals/inquiry-anchored-learning-map-v0.1.md` §6.2）：`book_local_numbering`、`branch_conclusion_without_formula`、`target_expr_not_math`（warn）与 `section_anchor_not_heading`（info）。它们把 v0.8.0 的几条禁令变成定位到具体条目的审核信号；收到时按禁令修订后用 `supersedes` 重提。

## 仓库版变更（v0.9.0）

- 对齐 `mathscape-mcp/25`：新增只读 `inquiry.list` 与 `propose_changes.serves`。`SKILL.md` §4.4 规定先读用户的问题、提案写明服务哪个问题（或 `"exploration"`），并按问题的主模式（mastery / unblock / perspective）决定扩图深度；问题只属于用户，Agent 不创建、改写或关闭。

## 仓库版变更（v0.9.5）

- 对齐 `mathscape-mcp/26`：`inquiry.list` 的每个问题附带用户的演绎回执（形式、正文摘录、自评、覆盖的提案、倾听轮数）与「已理解」时的 resolution。`SKILL.md` §4.5 规定：按回执决定下一步扩图；「讲给小π听」一轮（`mathscape.receipt_listen`）按 `feynman_align` 倾听，不认证、不打分、不提案；Sage / Lean 检查可选，只在有可运行代码或具体断言值得核验时调用，结果只算证据。

## 仓库版变更（v0.9.6）

- `SKILL.md` §4.4 第 3 条：用户聚焦的问题现在随每一轮（普通消息、`user.ask` 回答、手稿提交）以 `mathscape.inquiry_focus` 送达；工具表未变（`mathscape-mcp/26`）。

## 仓库版变更（v0.10.0）

- 对齐 `mathscape-mcp/27`：新增 `curation.request`（普通轮次请用户批准一次取材，非阻塞）与 `ingest.propose`（仅取材轮次，提交取材清单）。`SKILL.md` §4.6 规定何时请求、取材轮次能做什么（批准范围内只读 shell / 联网）、只交清单不搬运内容、不写图。

## 仓库版变更（v0.10.1）

- 取材区：取材清单由 Desktop 放进工作区 `shelf/`，每轮以 `mathscape.shelf` 列出；Agent 用自己的 shell / 文件工具只读访问。取材区不是来源层：不能作为提案证据，需用户手动「登记为来源材料」后才能引用（`SKILL.md` §4.6 第 5 条）。工具表未变（`mathscape-mcp/27`）。

## 仓库版变更（v0.10.2）

- `SKILL.md` §1 统一收口四类轮次路由（`mathscape.ink_alignment`、`mathscape.receipt_listen`、`mathscape.curation` 快车道与“先理解、后按主模式沉淀进地图”的普通探索规则），消除与常规建图开场的冲突。
- `SKILL.md` §4.6 与取材区提示统一注明优先使用原生只读文件工具（`read` / `grep` / `glob` / `list`），在后端允许时配合只读 shell（`rg` / `cat` / `ls`），保证 Codex 与 OpenCode 双端一致读取 `shelf/`。工具表未变（`mathscape-mcp/27`）。

## 仓库版变更（v0.10.3）

- 对齐 [以问题为锚的资料工作台与理解档案 v0.2](../../docs/proposals/inquiry-curation-v0.2.md)（Slice E + F）：`ingest.propose` 新增可选结构化 `dossier`（`premise_note`、`sections`、`gaps`、`follow_up_questions`），由 Desktop 确定性渲染问题导览 `INDEX.md`；`SKILL.md` §4.6 补充「区分引子页 vs 一手正文（arXiv 优先正文、仓库优先汇总）」「按主模式控制取材节奏」及「普通对话先读聚焦问题的 `INDEX.md`」纪律。工具表未变（`mathscape-mcp/27`）。

## 仓库版变更（v0.10.4）

- 对齐 `mathscape-mcp/28` 与 [提案一 §9](../../docs/proposals/sage-probe-and-interactive-scene-v0.1.md)：
  - 新增 `sketch.propose` 与 `sketch.get` 及 `references/sketch-explainer-guide.md`，用于在零权限断网沙箱中桥接开放域工程架构、数据流与空间同构（内置 Sketch Kit 主题、信号流动/脉冲动效、不坍缩水平柱条、代码行联动高亮、`window.ms.stepper` 可播放时间轴与离线 KaTeX 桥接，≤ 48 KiB，固定 `illustration` + 必填 `caveats`），与 `sage.probe`、`scene.propose` 构成三层互补分工；
  - 修订 `references/ink-alignment-postures.md`：在 `stuck_diagnose` 中区分纯数学证明卡壳与 `unblock` 工程/代码映射卡壳（允许给出带 shape 注释的最小骨架代码与数值对照），并在手稿对齐纪律中显式接通 `sage.probe` / `sketch.propose` / `scene.propose` 的触发时机。

## 仓库版变更（v0.10.19）

- 对齐 E1–E5 全量验收闭环（`mathscape-mcp/33`，工具表不变）：
  - 清理 `SKILL.md`、`references/runtime-capabilities.md` 与 `references/creation-rules.md` 中过时的 `mathscape-mcp/21` 标注及 `emir.upsert_proof_*` / `rdtx.upsert_*` / `rdtx.attach_edge_evidence` / `rdtx.record_failure`「假定工具 / 不可用」残留，明确 19 类可写对象均已由 `propose_changes` 原生支持，12 类系统对象与 `TrustRecord` 继续锁定为只读/服务端专属；
  - 同步更新 `SKILL.md` §2 与 `runtime-capabilities.md` 中的 `workspace.search`（`transport`/`macro`/`shelf`/`semantic_kind`）、`graph.get` 读时派生字段及 `graph.neighborhood` `preset: "proof_local"`，并补齐 §4.1 全部 19 类 `staged_ids` 计数前缀；
  - 在 `SKILL.md` §4.3 / §4.4 与 `references/creation-rules.md` 补充「EMIR 新对象按需选型与三模式克制准则」及场景速查表（先写轻量 `proof(outline_only)`、双程与单向求值 `transport` 拆分、`sage.probe` → `evidence(counterexample)` 精确 `broken_guards` 闭环、按 `unblock`/`mastery`/`perspective` 控制展开深度），防止能力齐全后出现炫技式过度建图。

## 仓库版变更（v0.10.20）

- 对齐 `mathscape-mcp/34`（C1 手稿优先共识状态卡与轻量 F 同步）：
  - 新增回合绑定草稿工具 `claim.upsert`（26 个工具；只写独立草稿表 `working_claims`，绝不修改正式地图），支持 `sketching | probing | agreed_gap | converged` 双向收敛与手稿快照锚定；
  - 同步更新 `references/guided-exploration.md`、`SKILL.md` 与 `references/runtime-capabilities.md`：明确仅在聚焦问题进入搭桥/排雷/证明分支/方法沉淀且用户接话或交出手稿时开卡（模式 1 顺手锚定、倾听轮、取材轮绝不开卡），每轮单焦点 1 处检验，收敛即停等用户点击「沉淀进地图」再编译最小 EMIR 提案。

## 仓库版变更（v0.10.21）

- 同步学习路线阅读流与活主干闭环（工具表不变，仍为 `mathscape-mcp/34`）：
  - 修订 `references/study-route-guide.md`：明确 `pin` 优先级（已接受 `source` 单元 > `markdown` 精准块级 `md_byte_range` > 未解析时的 `pdf` 页序），停用 `minutes` 打卡估时并鼓励精炼行动指引；
  - 接入每轮只读上下文 `[mathscape.active_route]`，让 Agent 能感知用户当前聚焦问题下已保存的活跃路线、当前步、已完成状态与步骤笔记，顺着用户的真实调整推进主干。

## 仓库版变更（v0.10.22）

- 提升 `propose_changes` 编译一次通过率（工具表不变，仍为 `mathscape-mcp/34`）：
  - 在 `references/creation-rules.md` 新增「高频复合字段 JSON 骨架速查」（覆盖 `preferred_labels`、`StructuredText`、`semantic_entity` 嵌套主体与 `guard_partition`、`SourceContext` 三种合法形态、`dialect_scope.conventions[]` 枚举、`Binder`/`PaidByRef`/`MacroExpansionRef`/`FieldChange`）；
  - 配套服务端语义载荷校验错误提示增强（对 untagged enum 与同对象并存的常见结构误写一次给出可操作 `hints`）。

## 仓库版变更（v0.10.23）

- 对齐 `mathscape-mcp/35`（C2 共识编译溯源与 R4 实质改写异步复核闭环，27 个工具）：
  - `propose_changes` 支持顶层 `origin_draft_id`，将编译后的提案与参与式 `WorkingClaim`（含原手稿快照与 `?` 缺口）绑定；接受（含部分接受）时原子转正 `promoted` 并保留双向溯源；
  - 新增回合绑定元数据工具 `review.record_verdict`，承接 `[mathscape.review_delta].pending_agent_reviews` 对用户实质数学字段修改的异步复核（`confirmed` 静默消标 / `counterexample_warning` 挂反例警告而不覆写用户地图，遵守 D18 与 V7）。
