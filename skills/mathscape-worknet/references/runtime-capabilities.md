# Mathscape 运行能力表

skill 不能假设文档里写出的工具已经存在。每次启动一个工作 round，都先查看本轮实际挂载的 mathscape 工具（MCP 协议层的 `tools/list` 由 harness 调用，不是 Agent 可调用的工具），再把能力分成下面三类。

## 普通问答和共建

跟随 SKILL.md §1。先做用户正在问的事。需要引导时读 [六种场景与自由手稿](guided-exploration.md)，主动要求例题或确需实验时读 [例题设计与自验](problem-design-guide.md)。「可以怎么问」只在发送前编辑草稿。收到的仍是普通用户消息，引文仅用于定位。聚焦问题下进入共建梳理时，可用 `claim.upsert` 维护单焦点「共识状态卡」（仅草稿，不改正式地图）。提问、试算、更新共识卡或提交手稿都不会自动生成地图提案或用户演绎回执。

## 已实现的只读能力

通常包括：

- `workspace.search`（支持 `note`、`source_unit`、`theory`、`semantic_entity`、`representation_core`、`transport`、`macro`、`material`、`snapshot`、`shelf`，支持可选 `semantic_kind` 过滤七种共享子类，以及 `scope: "investigation"` 检索本会话暂存）
- `graph.get`（支持来源层及全部 16 类语义、表示、证明局部、证据/画像/适配与 R/D/T/X 对象，在 `semantic` 字段返回结构化内容，并附带读时 `effective_assumptions`、`direction_semantics`、`reuse_sites` 与 `extension_event`）
- `graph.neighborhood`（`preset` 支持 `heuristic` 默认跨书启发邻域（折叠证明局部）、`structural`、`semantic_only`、`proof_local`（展开证明上下文/状态/过渡/推理/表达式与局部挂账）及 `raw`；`edge_types` 支持全部 58 种结构、来源、语义、表示、证据/适配与 R/D/T/X 关系）
- `material.read`
- `material.grep`
- `material.locate`（把一段原文换成快照里的精确 `md_byte_range`，供 `propose_changes` 的 source_span 使用）
- `pdf.outline`
- `ink.page_image`
- `pdf.page_image`
- `mathlib.search`
- `lean.check`
- `sage.docs`（对本机常驻 SageMath / SymPy 运行时命名空间做只读签名与文档自省，版本与本地环境 100% 同步）
- `sage.probe`（纯 Python 符号/数值计算探针，生成不可变 `SageProbeReceipt v0` 与精确 LaTeX/表格输出；显式标注 `backend_kind` 与 `exactness`，绝非 `kernel_verified`）
- `scene.propose`（校验并持久化声明式交互数学场景 `MathSceneIr v0`，支持 `matrix_stepper` 矩阵步进、`vector_space_3d` 轻 3D 子空间/超平面/滑块与 `composite` 双栏复合视图；须附认识论 `caveats`，不修改正式地图）
- `scene.get`（按 `scene_id` 读回已持久化的交互数学场景）
- `sketch.propose`（校验并持久化受控沙箱交互图解 `math_sketch v0`，用于在断网零权限 iframe 中桥接开放域工程结构、数据流与空间同构；上限 48 KiB、固定 `illustration` 且必填 `caveats`，不修改正式地图）
- `sketch.get`（按 `sketch_id` 读回已持久化的受控沙箱交互图解）
- `inquiry.list`（列出用户自己的学习问题：原话、精确问法、主模式、状态、服务它的提案、用户的演绎回执与自评；只读，Agent 不能创建或改写问题和回执，见 SKILL.md §4.4–§4.5）
- `curation.request`（普通轮次里请用户批准一次取材：要读的目录、URL / 搜索主题、是否联网、理由、服务的问题；非阻塞，返回 `next: end_turn`；只有用户或仍有效的授权能批准，见 SKILL.md §4.6）
- `ingest.propose`（只在取材轮次里可用：提交取材清单，路径须在批准的目录内，URL 须已批准联网；由用户勾选、Desktop 按原字节入库，见 SKILL.md §4.6）

这些工具用于找现状、读原文、看手稿、查数学库、做秒级符号/数值验算和取得 Lean 回执。它们不能直接改变正式地图。

### 读工具的成本与副作用

找东西时先用便宜的工具，把昂贵的调用留给已确认的目标。耗时随材料和机器变化，下表只给分级。

| 成本 | 工具与用法 | 副作用与注意 |
| --- | --- | --- |
| 便宜 | `workspace.search`、`graph.get`、`graph.neighborhood`、`pdf.outline`、`material.read` 读已解析的页 | 无写入。`pdf.outline` 不运行 Marker，有解析视图时附带 `coverage`，可看出哪些页已解析 |
| 中等 | `pdf.page_image`（每页一张图，占用上下文）、`material.grep` 收窄到一两本书 | 都不运行 Marker。`material.grep` 对整本、多本 PDF 逐页查文本层时会明显变慢；扫描页没有文本层，永远搜不到 |
| 昂贵且有副作用 | `material.read` 读尚未解析的 PDF 页 | 在本次调用里同步运行 Marker，可能耗时数分钟，每次最多新解析 12 页，新快照写入工作区解析缓存。只用于已确认的目标页 |

一次观测（2026-12，四本教材）：`workspace.search` 约 0.03 秒，`pdf.outline` 约 0.08 秒，`pdf.page_image` 约 0.8–0.9 秒，读已解析页约 0.1 秒，`material.grep` 查四本教材约 38 秒，读未解析页 72–90 秒。导航策略见 `pdf-navigation-guide.md`。

## 已实现但受限的文件暂存

`artifact.stage` 只接受受控文本内容，要求非空 round token。它是文件暂存入口，不是正式图写入口。它可以保存：

- 对象卡草案；
- 方言和表示草案；
- proof route 草案；
- I1–I7 检查报告；
- Markdown 或 Lean 文件。

它不会创建正式 Artifact、source_unit、语义节点或地图关系。暂存记录的状态仍然是 staged/blocked，不能被 Agent 自行接受。

## 已实现的轮次绑定提案与追问能力

在绑定了 `--round` 的会话（如桌面端沙箱对话）中包括：

- `propose_changes`（校验并写入本调查的 staged/blocked 提案，支持顶层 `origin_draft_id` 绑定来源共识卡，不直接改正式地图）
- `get_change_set`（按 id 读取本调查提案内容、诊断与 staged_ids）
- `list_change_sets`（列出本调查提案及可用于修订的 supersedes 对象）
- `user.ask`（非阻塞写入待用户确认问题卡片并返回 `next: "end_turn"`；同轮发出后不可再调 `propose_changes`）
- `claim.upsert`（C1 草稿层：创建或更新当前聚焦问题下唯一一张活跃「共识状态卡」`working_claims`，支持 `sketching | probing | agreed_gap | converged`，绝不修改正式地图或创建提案）
- `review.record_verdict`（C2 / V7 异步复核：对 `[mathscape.review_delta].pending_agent_reviews` 中用户实质修订并接受入图的对象记录 `confirmed` 静默消标，或 `counterexample_warning` 挂上可复查反例警告；只写 `map_object_review_states` 元数据，绝不改写 `map_objects` 或提升 `Trust`）

## 仅由桌面端审核执行、不在 Agent 工具表中的能力

- `plan_change_set_accept`
- `accept_change_set`
- `discard_change_set`

如果本轮工具列表中没有某项写或追问工具，Agent 不得假装调用成功。可以把草案放进 `artifact.stage`（若已挂载）或 scratch，并在输出中写 `deferred_capability`。

## 历史设计名与当前写入口映射（`mathscape-mcp/33`）

自 `mathscape-mcp/33`（E1–E5 全量验收闭环）起，**全部 19 类可写 EMIR / RDTX 对象均已由 `propose_changes` 原生支持**（详见 `SKILL.md` §4.2 与 `docs/semantic-write-contract.md`），不再需要独立的假定写入工具。若在早期研究文档或案例笔记中看到下列历史设计名，请直接映射到对应的 `propose_changes` 条目，**不要把它们标成 `unavailable` 或跳过建图**：

| 早期设计名（已收口） | 当前原生写入口（均经 `propose_changes` → `staged` → 用户审核） |
| --- | --- |
| `emir.upsert_proof_context` / `emir.upsert_proof_state` | `proposed_objects` 中的 `kind: "proof_context"`（含 `introduced_assumptions`）、`kind: "proof_state"`、`kind: "proof_transition"`、`kind: "expression_candidate"` |
| `rdtx.upsert_node(R / T / X)` | `kind: "representation_core"`（及 `operational_profile`）、`kind: "transport"`、`kind: "macro"` |
| `rdtx.upsert_edge(D / T)` | `kind: "inference"`（固定表示内 AND 推理）、`kind: "transport"`（跨表示运输）、`kind: "proof_transition"` |
| `rdtx.upsert_debt` / `rdtx.upsert_guard` | `kind: "debt"`（`attached_to` 已覆盖全部可挂接端点，`failure_mode` 含 `step\|branch\|transport`）；守卫内聚于 `declaration`/`problem_schema`/`method_pattern`/`transport`/`theory_adapter` |
| `rdtx.upsert_lemma` | 共享引理建为 `kind: "semantic_entity"`（`semantic_kind: "declaration"`, `declaration_kind: "lemma"`） |
| `rdtx.attach_edge_evidence` / `rdtx.record_failure` | `kind: "evidence"`（含 `source_quote` / `computation` / `counterexample` 含 `refutation_scope` 与 `broken_guards` / `llm_analysis` / 受控 `typecheck` & `kernel_certificate`）与 `exclusions` |

**仍严格属于服务端/用户专属、Agent 永远不得直接写入的边界**：

- `emir.upsert_trust_record`（`TrustRecord` 与正式认证状态只由服务端校验管线或用户审核签发，禁止在提案中写 `trust` 或保留派生字段）；
- 12 类系统签发对象（`source_work`、`source_edition`、`source_artifact`、`ingestion_request`、`ingestion_result`、`conversion_run`、`document_index`、`region_candidate`、`map_build_unit`、`boundary_issue`、`parse_issue`、`quality_report`），提交即报 `forbidden_system_kind`。

## 能力状态的写法

对每个本轮需要的工具写一行（以本轮实际挂载为准）：

```text
workspace.search        implemented
propose_changes         implemented_staged_only
lean.check              unavailable
artifact.stage          implemented_round_bound
```

“unavailable” 代表本轮不能继续依赖它；不代表工作区永远没有该对象。

## Mathscape 沙箱运行时（当前版本）

在 Mathscape 桌面端的沙箱对话中，本轮的实际情况是：

- **挂载的 mathscape 工具**：`workspace.search`、`material.read`、`material.grep`、`pdf.outline`、`graph.get`、`graph.neighborhood`、`ink.page_image`、`pdf.page_image`、`mathlib.search`、`lean.check`、`propose_changes`、`get_change_set`、`material.locate`、`list_change_sets`、`user.ask`、`sage.docs`、`sage.probe`、`scene.propose`、`scene.get`、`inquiry.list`、`curation.request`、`sketch.propose`、`sketch.get`、`claim.upsert`、`review.record_verdict`。提案工具只写当前沙箱副本的 staged/blocked 记录，共识草稿与异步复核工具只写独立元数据表；接受和丢弃仍由 Desktop 审核命令完成。
- **向用户追问确认**：遇到章节指代歧义、升格粒度选择、超范围清理、手稿字迹不清或需要用户附上手稿快照时，调用非阻塞追问工具并在收到 end_turn 后立即结束本轮；用户的选项、补充说明与手稿快照引用会在下一轮上下文的回答块中返回（详见 SKILL.md §4.3）。
- **对话连续性**：同一沙箱会话的各轮延续同一条 Codex 线程，之前轮次的工具调用与结果都保留在上下文中。每个非首轮开头会有一段「自上轮以来工作区变化」摘要（用户可能在两轮之间接受、丢弃提案或改动地图）；与旧结果冲突时以摘要和本轮新调用的工具结果为准。若出现「上下文已降级」，说明线程无法恢复，此前只剩文字转录；出现「工具/skill 已更新」时，按提示重读变化的部分。
- **汇报提案数量**：以 `propose_changes` / `get_change_set` 返回的 `staged_ids` 为准（按 19 类可写对象的 id 前缀分来源层、语义/表示层、证明局部层、证据/画像/适配层与演绎层计数），不要凭记忆估算（见 SKILL.md §4.1「汇报数量」）。
- **找回之前的提案**：旧提案的 id 和状态可能已变，修订旧提案前先调用只读的提案列表工具（见 SKILL.md §4.1「修订」），它只列本沙箱会话的提案，并给出可直接用于修订的对象。
- **未挂载**：`artifact.stage`。文件草稿仍写入 scratch；需要登记来源时使用 `propose_changes`，不能把文件暂存冒充正式地图写入。
- **harness 自带的文件与 shell 工具**：只能写会话 scratch 目录（路径见本轮 developer instructions）；工作区副本、本 skill 目录和 Lean profile 都是只读；网络关闭。scratch 中的文件是草稿，不是地图变更，也不会提升任何可信状态。
- **Lean 草稿**：写在 scratch 中，用 `lean.check` 检查，不要直接运行 `lake build` 或修改 Lean profile 的依赖。编译通过只说明 Lean 接受了这段代码，不说明它忠实于原文或证明完整。
- **SageMath / SymPy 探针**：优先用 `sage.docs` 核对纯 Python API 签名，再用 `sage.probe` 做符号验算、反例构造或跨域公式快检（详见 `references/sage-probe-guide.md`）。`sage.probe` 是只读计算探针，回执永远是 `computational_probe`，绝不替代 `lean.check` 的内核验证。
- **交互数学场景**：当「逐列叠加 / 矩阵分解 / 子空间投影与参数穿过超平面」本身是学习目标时，先用 `sage.probe` 算准精确符号元素与 3D 基点并拿到 `receipt_id`，再调用 `scene.propose` 生成 `matrix_stepper`、`vector_space_3d` 或双栏 `composite` 场景（详见 `references/math-scene-guide.md`）。场景永远是 `illustration` / `numeric_check` / `sourced_figure`，绝不是形式证明。
- **受控沙箱交互图解**：当用户卡在工程架构、双路数据流或二分图 ↔ 矩阵列 ↔ 残差流等空间同构且 `scene.propose` 原语不适用时，调用 `sketch.propose` 生成轻量交互图解（详见 `references/sketch-explainer-guide.md`，复用宿主 Sketch Kit 主题与离线 KaTeX，≤ 48 KiB，零外链/零网络，固定 `illustration`）。不要用它替代本应由 `scene.propose` 承接的数学核心场景。
- **本 skill**：只读，不要尝试修改；需要改动时在回复中提出。
