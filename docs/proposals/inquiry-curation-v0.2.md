# 以问题为锚的资料工作台与理解档案：取材演进设计 v0.2

状态：Slice E + F（#118）和 Slice G（#121）已合入主干。G 于 2026-12-16 完成桌面回归，#123 追加两层问题下的只读继承与子级冻结。承接 [以问题为起点的取材 v0.1](inquiry-curation-v0.1.md)（特别是 §9 取材区修订）、[以问题为锚的学习地图 v0.1](inquiry-anchored-learning-map-v0.1.md) 以及普通工作区原生小π（`workspace:main`）。

---

## 0. 缘起：从真实 `unblock` 实测看到的 6 个 Gap

2026-12-11 在普通工作区中以真实问题（`mode = unblock`：围绕一篇博客追问 Astra 如何锁定 Qwen3.5-0.8B 病灶结构）实测了 v0.1 取材全链路。实测证实**顺藤摸瓜与 `shelf/` 落盘的主干已经跑通**（从 1 个博客 URL 追查到实验日志仓库、落盘 14 份文件并纠正了用户提问中的「测试集 vs 练习集」前提偏差），但也暴露了 v0.1 作为「一次性文件清单搬运工」与「长期笔记系统中的问题资料工作台」之间的 6 个结构性 Gap：

1. **只停在引子壳子，未升级为一手正文**：arXiv 引用只抓了 `/abs/` 摘要页而非 `/html/` 或 `/pdf/` 正文；顺手塞入无关背景仓库首页 README；对含整理汇总（如 `readable/trajectory.md`）的仓库反而盲翻几十个裸代码片段。
2. **网页入取材区丢图，登记来源时不回补**：`fetch_for_shelf` 把图片降级为 `*[图片：...]*` 占位，用户后续点「登记为来源材料」时直接导入无图 Markdown，导致原网页关键图表永久丢失。
3. **扁平命名抹掉路径语义，且人机双盲**：`shelf/<req>/05-answer.md ~ 08-answer.md` 拍平了原仓库目录层级；用户在 UI 中**无法点开阅读 `shelf/` 文件**（必须盲目登记污染地图才能进阅读器）；`shelf/` 也不进入 `workspace.search` / `material.grep`。
4. **深度探索认知挥发 + 过程黑箱 + `scratch/` 残留**：本次取材耗时 8 分 34 秒、在主对话共用的 `.mathscape/dialogue/scratch/` 留下 74 个临时文件（3.5 MB），但取材线程结束后结构化理解几乎全部蒸发，只剩一段短 summary 和 14 条平铺理由，且 Desktop 结束后又重复下载了 14 个 URL。
5. **本地目录输入不适配模糊问题的渐进探索**：本地目录强行单次筛选并拍平拷贝（默认 ≤30 文件、≤8 MiB），既破坏代码 `import` 与相对路径引用，又在问题仍模糊时「一锤子裁死」——后续主对话发现需要目录中其他文件时无权访问。
6. **取材断流与长期回溯断链**：取材完成后主对话保持沉默，缺少一键接续；更重要的是，**当问题被标为「已理解」后，用户在「我的问题」详情里根本看不到该问题的取材区文件、资料导览，也无法从回执直跳原对话轮次或直接重放该问题下生成的交互实验（`math_scene` / `sage.probe`）**。

---

## 1. 核心模型：以问题为锚的「理解档案（Inquiry Dossier）」

v0.2 的核心定位跃迁，是把「取材」从**一次性外部文件清单**升级为**挂载在问题下的资料工作台与可长期回溯的理解档案**：

| 维度 | v0.1 现状 | v0.2 目标模型 |
|---|---|---|
| **Web 引子展开** | 抓到链接即交 `/abs/` 或 README；丢图且登记不补图 | 区分「引子页 vs 一手正文」，优先取论文正文/仓库汇总与带输出日志；登记网页时回补图片 |
| **本地目录输入** | 单次挑 ≤30 文件拍平拷贝进 `shelf/`，丢目录树、事后失联 | 支持**问题级只读挂载（Mounted Root）**自由翻阅完整目录树；结项时仅冻结实际被引用的关键文件 |
| **组织与交接** | `01-xx ~ 14-xx` 扁平堆放；探索结构随线程关闭蒸发 | 保留语义相对路径 + Desktop 确定性生成结构化 **`INDEX.md`（问题资料导览）**，含前提校准、子问题导航、缺口与延伸问题 |
| **阅读与检索** | 用户点不开 `shelf/`；`workspace.search` 搜不到 | **点击即在应用内只读预览**（不污染地图）；`workspace.search` / `material.grep` 支持可选检索问题资料区 |
| **长期回溯** | 取材沉入时间流「取材记录」，与已理解的问题脱钩 | 每个问题（无论 `open` 还是已 `answered`）本身就是完整理解档案：一页贯通**问题 → 资料导览与文件 → 地图/实验 → 回执与反馈** |

### 必须守住的四条不变式

1. **权限边界不放松**：取材线程权限仍在启动前由操作系统沙箱（Codex permission profile）或审批层（OpenCode）固定；取材线程永不直接写工作区正式目录，`shelf/` 文件与 `INDEX.md` 均由 Desktop 校验后确定性落盘。
2. **学习者主权不越界**：只有用户能创建、改写、关闭「我的问题（`inquiries`）」。取材线程产出的前提校准、子问题拆解与延伸问题属于**交接建议**，绝不自动写入 `inquiries` 表；需用户点击确认后才「转为我的问题」或「发给小π」。
3. **资料区与来源层清晰分层**：问题资料区（`shelf/` 与只读挂载目录）服务于自由阅读与探索，**不上地图**；只有需要沉淀地图对象与字节级证据锚点时，才由用户显式「登记为来源材料」进入不可变 Artifact Pool。
4. **长期笔记不断链**：外网资料在落盘时即固定原字节与 sha256；本地挂载目录在引用或结项时提供关键文件一键冻结快照，确保数月后重温「已理解」问题时 100% 可复现。

---

## 2. 结构化 `INDEX.md`（问题资料导览）与 `ingest.propose` 扩展

### 2.1 为什么不单独拆分 `QUESTIONS.md`

取材线程作为独立线程，确实会产生三类主对话与用户都急需的「问题类产出」：
1. **前提校准（Premise Check）**：发现原问题中的前提偏差或术语错位（如实测中的「测试集 vs 练习集」）；
2. **引导性子问题拆解（Sub-questions → Files）**：把模糊大问题拆成 2–4 个具体子问题，并直接把最相关的材料挂在子问题下；
3. **已知缺口与延伸分叉（Gaps & Follow-up Forks）**：明确告知哪些信息未公开/未找到（防止主对话盲找或幻觉），并列出值得进一步追问但不必在本轮展开的衍生方向。

如果把「文件列表」放进 `INDEX.md`、把「问题」拆进 `QUESTIONS.md`，会立刻造成双文件割裂与同步漂移。**正确做法是让 `INDEX.md` 本身以子问题为骨架组织资料树**——人一眼看清先读哪份、回答哪一环；主对话小π首轮读一份 `INDEX.md` 就能按需精读具体文件，无需重走 8 分钟的探索弯路。

### 2.2 确定性生成机制（不靠模型自由写文件）

为保持取材线程不可写工作区正式目录的安全边界，扩展 `ingest.propose` 的可选参数 `dossier`：

```json
{
  "items": [ ... ],
  "dossier": {
    "premise_note": "原问题假设用测试集定位病灶；实测日志表明 Astra 仅用 GSM8K/MATH 练习集，测试集只用于事后评估。",
    "sections": [
      {
        "sub_question": "循环病灶方向是如何从激活中构造出来的？",
        "item_indices": [3, 4],
        "reading_note": "先看 prompt 约束，再看 t008 中四对上下文残差差计算。"
      }
    ],
    "gaps": [
      "完整激活缓存（.npy）与逐题生成文本未公开，无法在本地重算逐题统计。"
    ],
    "follow_up_questions": [
      {
        "question": "Gemma 3 270M 不循环时的权重编辑为何效果不同？",
        "reason": "博客 Additional experiment 与仓库 gemma_followup/ 提供了对照样本。",
        "suggested_scope": "https://github.com/RikiyaT/lm_understand-logs/tree/main/exp8_math/gemma_followup"
      }
    ]
  }
}
```

- **存储**：`dossier` 校验后以结构化 JSON 存入 `curation_requests.dossier_json`。
- **落盘**：Desktop 将清单文件全部放入 `shelf/` 后，**确定性地渲染** `shelf/<inquiry-slug>/INDEX.md`（若同一问题经历多轮取材，按取材轮次增量更新/合并导览），结构固定为四段：
  1. **问题锚点与前提校准**（原话、模式、前提校准提示）；
  2. **按子问题组织的材料地图**（每个子问题下挂相对路径链接、阅读提示、来源出处）；
  3. **材料缺口与延伸问题**（已知缺口 + 可选衍生方向）；
  4. **来源总表**（相对路径、原始路径/URL、媒体类型、字节数、是否已登记为来源材料）。
- **UI 交互**：前端直接读取结构化 `dossier`，将 `premise_note` 高亮置顶，并为每条 `sub_question` / `follow_up_questions` 提供「**问小π**」与「**记为我的问题**」快捷按钮。
- **主对话上下文注入**：`[mathscape.shelf]` 改为**聚焦问题优先**——优先注入当前聚焦问题的 `index_path`、`premise_note` 与分组条目（不再对全工作区所有历史取材做 40 条硬截断导致早期重要资料对当前问题隐身）。

---

## 3. 路径保真、一手正文升级与取材过程治理

### 3.1 保留语义相对路径（告别 `05-answer.md` 拍平）

`shelf/` 目录改为按问题分组，并在问题目录下保留来源的语义相对路径（同时完全兼容读取 v0.1 既有的 `shelf/<req-8>/NN-name` 旧路径）：

| 来源类型 | 目标相对路径规则 | 示例 |
|---|---|---|
| 问题资料导览 | `shelf/<inquiry-slug>/INDEX.md` | `shelf/inq-cb9bb3f7/INDEX.md` |
| GitHub 文件 | `shelf/<inquiry-slug>/github/<owner>/<repo>/<path>` | `shelf/inq-cb9bb3f7/github/RikiyaT/lm_understand-logs/exp8_math/runs/p50c/turns/t068/answer.md` |
| 其他网页 / 论文 | `shelf/<inquiry-slug>/web/<host>/<path-slug>.<ext>` | `shelf/inq-cb9bb3f7/web/arxiv.org/pdf/2406.11717.pdf` |
| 本地目录冻结文件 | `shelf/<inquiry-slug>/local/<root-name>/<rel-path>` | `shelf/inq-cb9bb3f7/local/attn-notes/src/model.py` |

- 无关联问题的取材落入 `shelf/general/<req-8>/...`。
- 同一问题下重复采到相同来源路径时，按内容哈希去重或原地更新，不产生重复副本。

### 3.2 从引子升级为一手正文与图表保真

1. **提示词与协议引导（`CURATION_RULES` + `SKILL.md`）**：
   - 明确区分**引子页**与**一手可索引材料**：
     - 论文类链接（如 `arxiv.org/abs/<id>`）在正文对理解核心方法有实质价值时，优先提交 `/html/<id>` 或 `/pdf/<id>`，而非只交摘要页；
     - 仓库/日志类来源先检索总览与汇总文档（如 `README`、`readable/`、`final_report`），再精确补充关键代码与对应输出，避免盲翻大量裸碎片；
     - 不为背景常识顺手填充无关的首页 README。
   - 按 `inquiry.mode` 调整探索节奏与预算：
     - `unblock`：聚焦最短因果链，优先总览 + 3–8 份最关键一手文件，尽快收束交回主对话；
     - `mastery` / `perspective`：允许覆盖更完整的章节、对照实现与原论文。
2. **抓取与登记保真（`web_snapshot` + `curation_import`）**：
   - `raw_file_url` 保持 GitHub `blob → raw` 改写，并允许配置学术直链规范化（如明确请求论文 PDF 时的处理）；
   - **网页图片回补**：当用户对 `media = web` 的取材区条目点击「登记为来源材料」时，Desktop 默认按原 `locator` 走完整 `import_web_page` 管线抓回正文与图片资源入库（网络失败或页面已变更时回退导入 `shelf/` 中的冻结 Markdown 并提示用户）；此外可在后续视体积评估是否为 `shelf/` 网页同步缓存缩略/内联图。

### 3.3 取材过程卫生与可观测性

- **独立临时目录与自动清理**：每次取材线程使用 `.mathscape/dialogue/curation-tmp/<req-id>/` 作为 `scratch_dir`，取材结束（完成/失败/取消）后自动清理，并在应用重启时清扫中断遗留目录，**绝不污染主对话的 `.mathscape/dialogue/scratch/`**。
- **过程可见度**：取材卡片运行中展示**已用时长**、**阶段状态**与**最近步骤的可读摘要**（如正在读取的目录名、抓取的域名或搜索词），替代仅显示 4 条 `shell · running` 的黑箱体验。

---

## 4. 本地目录作为模糊问题输入：问题级只读挂载与结项冻结

当用户的输入是「本地一个包含若干代码、笔记、论文的大目录，且问题还比较模糊」时，v0.1 的「单次猜 ≤30 文件拍平拷贝进 `shelf/`」存在根本错配。v0.2 将本地目录支持升级为**「探索期只读挂载 + 结项期按需冻结」**的双阶段模型：

### 4.1 探索期：问题级只读挂载（Mounted Root）

- **入口**：在「我的问题」详情中，用户可直接点「**挂载本地目录**」（或在发起本地取材时勾选「同时作为本问题的只读参考目录挂载」）。
- **权限与安全**：
  - 挂载目录写入 `inquiry_mounted_roots`（校验绝对路径、无 `..`、非系统根目录），用户随时可一键「解除挂载」；
  - 当该问题处于聚焦状态时，主对话小π（以及该问题的取材线程）自动将该目录加入 Codex permission profile 的只读 `read_roots` / OpenCode 审批层只读路径白名单——**全程严格只读，零写权限**；
  - 主对话小π可通过原生只读文件工具 / 只读 shell 自由浏览完整目录树，**不受 30 文件 / 8 MiB 硬上限限制**，代码 `import` 与 Markdown 相对路径完全保持原貌。
- **与取材线程协同**：用户既可以「挂上目录直接和小π边聊边摸清问题」，也可以「在挂载目录上跑一轮取材，让 Agent 扫一遍目录生成 `INDEX.md` 导览，后续主对话继续按需深挖任意文件」。

### 4.2 长期沉淀期：引用即快照 / 结项按需冻结

为解决本地外部目录日后被移动、改名或修改导致笔记断链的问题：
- **显式引用可随时冻结**：在阅读器预览挂载目录中的某个文件时，或将某文件附入回执 / 登记为来源材料时，Desktop 按原字节 + sha256 冻结一份副本进 `shelf/<inquiry-slug>/local/...`（或直接入 Artifact Pool）。
- **「标为已理解」结项检查**：点击「标为已理解」时，若该问题存在挂载目录且导览/回执引用了其中的若干本地文件，弹窗提供勾选列表（默认勾选已被导览/回执引用的关键文件）：「**冻结这 N 份关键文件到问题资料区，确保之后原目录变动仍可回溯**」（其余未引用的大目录文件不冗余拷贝）。

---

## 5. 笔记系统的完整回溯体验：问题即理解档案

当一个问题完成取材、讨论、推导甚至被标为「已理解」数月之后，用户重新打开「我的问题」点开它，必须在**同一个视图**里直接回溯完整理解链条，无需去翻时间流「取材记录」或 Finder：

### 5.1 问题详情（`InquiryView`）统一聚合四块内容

1. **问题与结论**：原始问法、精确问法、学习模式演进、最终理解总结（`resolution.summary`）。
2. **问题资料区（直接按 `inquiry_id` 聚合）**：
   - 置顶 **`INDEX.md`（资料导览）** 入口与前提校准提示；
   - 列出归属该问题的全部取材文件（按导览分组或相对路径树展示，注明 `取材区` / `已登记为来源材料` 状态）与已挂载的本地只读目录；
   - **应用内直接只读预览**：点击 `INDEX.md`、任意 `shelf/` 文件或挂载目录文件，**直接在右侧 Reader 打开只读视图**（Markdown + KaTeX、代码高亮、PDF 浏览），无需先登记进地图；
   - 预览页顶部提供轻操作：「登记为来源材料」（按需入图）、「在对话中引用」。
3. **地图与交互实验回溯**：
   - 关联提案与地图对象（一键开启问题地图透镜）；
   - 聚合该问题聚焦轮次中产出的 **交互数学场景（`math_scene`）与 Sage 验算回执（`sage.probe`）**，支持在已理解的问题里直接重开「小π数学实验台」重温当初的推导动画或计算验证。
4. **我的演绎回执与对话回链**：
   - 保留文字、手稿快照（含「记为回执」一键通道）、代码回执及小π倾听反馈；
   - 回执新增可选轻量字段 `referenced_shelf_paths`，允许把「让我顿悟的那份取材区文件」直接挂在回执下（不强迫先入图）；
   - 每条 `listener_feedback` 基于已存储的 `thread_id` / `round_id` 提供「**跳回原对话轮次**」入口，一键定位到当时小π的完整解释上下文。

### 5.2 取材完成衔接与统一检索

- **取材完成一键接续**：取材卡片进入 `completed` 且 `shelf/` 落盘完成后，提供主操作按钮「**带着这批材料问小π**」（一键带聚焦问题发起首轮问答，引导小π先读 `INDEX.md` 展开解答）；
- **表单 URL 自动预填**：从问题详情点开「取材」时，自动从问题文本中提取 `http(s)://...` 预填至网址框（并自动勾选联网），减少手动复制粘贴；
- **统一只读检索**：`workspace.search`（前端全局搜索与 MCP）及 `material.grep` 新增可选范围 `include_shelf`（支持限定 `inquiry_id`），使「未入图但已归档的问题资料」对人和小π均可直接检索命中。

---

## 6. 数据模型与接口演进边界

预计通过一次增量迁移（`migrations/0033_inquiry_dossier.sql`）完成，保持对 v0.1 全部数据的零破坏向后兼容：

| 层 | 变更点 | 兼容性 |
|---|---|---|
| SQLite | `curation_requests` 新增 `dossier_json TEXT`、`index_shelf_path TEXT` | 旧记录为 `NULL`，按 v0.1 逻辑展示 |
| SQLite | 新增 `inquiry_mounted_roots(mount_id, inquiry_id, root_path, label, status, created_at, detached_at)` | 纯增量表 |
| SQLite | `inquiry_receipts` 新增 `referenced_shelf_paths_json TEXT`（或归入既有扩展字段） | 默认 `[]` |
| MCP (`mathscape-mcp`) | `ingest.propose` 新增可选 `dossier` 对象；`workspace.search` / `material.grep` 新增可选 `include_shelf`、`inquiry_id` 参数 | 纯向后兼容扩展 |
| Desktop IPC | 新增只读预览命令 `read_shelf_file(workspace/session, shelf_path)`、`read_mounted_file(inquiry_id, rel_path)`；挂载管理 `mount_inquiry_root` / `detach_inquiry_root` / `freeze_mounted_files`；`InquiryView` 增补 `curations`、`mounted_roots`、`scenes` 摘要 | 路径严格 canonicalize 校验，禁止越界与 `..` |

---

## 7. 分片实施路线（可独立交付与回归）

建议按 ROI 从高到低分三个切片落地，每个切片都能独立回归并立刻产生用户体感收益：

| 切片 | 目标 | 核心交付物 |
|---|---|---|
| **Slice E** | **立刻止痛：可读、可接续、可回溯、不留垃圾** | ① 取材独立临时目录 `.mathscape/dialogue/curation-tmp/<req-id>/` 并自动清理；② 应用内只读预览 `shelf/` 文件（点击取材条目直接进 Reader）；③ 取材完成「带着材料问小π」一键衔接 + 表单自动提取问题正文 URL；④ `InquiryView` 直接按 `inquiry_id` 聚合展示该问题的取材文件，已理解问题可直接回溯打开 |
| **Slice F** | **升级为有组织的资料工作台：`INDEX.md` + 路径与内容保真** | ① `ingest.propose` 支持 `dossier` 结构化字段，Desktop 确定性渲染 `INDEX.md` 并在 UI 提供前提校准/子问题/延伸问题快捷按钮；② `shelf/` 按问题保留语义相对路径；③ 升级 `CURATION_RULES`（区分引子 vs 一手正文、按 `mode` 控探索节奏）与卡片实时进度摘要；④ 网页登记为来源材料时回补图片；⑤ `[mathscape.shelf]` 按聚焦问题优先注入导览 |
| **Slice G** | **打通本地大目录与完整理解链条闭环**（已实现并完成桌面回归） | ① `migrations/0034_inquiry_slice_g.sql` 新增 `inquiry_mounted_roots` 与 `inquiry_receipts.referenced_shelf_paths_json`；② 问题级 `Mounted Root` 严格只读挂载（动态注入主对话/取材 `read_roots` 且变更自动回收会话）、应用内目录浏览/Reader 预览/按需及结项一键冻结到 `shelf/` 并刷新 `INDEX.md`；③ `workspace.search`（桌面 ⌘K 与 MCP）和 `material.grep` 覆盖 `shelf/`（支持 `include_shelf` / `inquiry_id` / `shelf_paths`，schema 升级至 `mathscape-mcp/29`）；④ 回执支持关联引用 `shelf/` 文件（点击直开只读预览）、倾听反馈支持「跳回原对话轮次」、`InquiryView` 统一聚合 `sketches` / `scenes` / `sage_probes` 快捷回放（并在聚焦问题轮次自动归档 `inquiry_id`） |

---

## 8. 非目标

- 不自动把取材区或挂载目录里的文件全量导入地图，地图的干净度与人工审核权保持不变；
- 不由 Agent 自动创建、修改或关闭用户的「我的问题」，延伸问题一律以建议呈现；
- 不向取材线程或主对话放开对工作区正式目录及外部挂载目录的写权限；
- 不做后台定时爬虫或网页增量同步，外网材料仍以抓取时刻的不可变字节为准。
