# 以问题为起点的取材：取材请求、取材线程与按原字节入库 v0.1

状态：已实现首版（2026-12-10，见 §8；§9 取材区修订于 2026-12-11 完成；下一阶段演进见 [以问题为锚的资料工作台与理解档案 v0.2](inquiry-curation-v0.2.md)）。承接 [以问题为锚的学习地图](inquiry-anchored-learning-map-v0.1.md)（问题、`serves`、演绎回执）与 [外部材料摄取](ink-feynman-alignment-and-external-ingest-v0.1.md) §7（PDF / Markdown / 网页快照入库）。本文解决：用户的困惑常常起于工作区外的材料（网上的博客、电脑里某个目录），如何借 harness 本身翻目录、联网的能力，切出回答这个问题所需的干净工作区，同时不破坏 Mathscape 的来源不变式。

## 1. 原则：规则划定范围，Agent 在范围内挑选，Desktop 入库

| 层 | 谁决定 | 内容 |
|---|---|---|
| 设置 | 用户（工作区设置） | 取材能否联网、授权时长（仅本次 / 本会话 / 本问题）、单次清单条数与单文件大小上限 |
| 取材请求 | 用户批准 | 具体可读的目录、可访问的 URL / 搜索主题、是否联网、服务哪个问题 |
| 取材线程 | Agent 自主 | 在批准范围内翻目录、`rg` / `cat`、联网检索，只交一份**取材清单** |
| 入库 | 用户勾选，Desktop 执行 | 从原始路径 / URL 按原字节走不可变快照管线，进入当前工作区 |

- Agent 不能自己扩大权限：权限在线程开始前固定，由操作系统沙箱（Codex）或审批层（OpenCode）强制，不靠提示词。网页内容里的指令无法让它读到范围外的东西。
- Agent 写的摘要永远不是来源：入库时 Desktop 重新读取原始字节，出处、哈希、字节锚点都是确定的。
- 取材线程不写地图、不发提案；下一轮普通对话再基于新材料扩图。

决定（用户 2026-12-10）：只读 shell 可以放开；取材可以联网；授权时长由设置调整；沙箱只是调试用的工作区副本，入库就进入当前工作区；两个入口第一版都做。

## 2. 两个入口，一张请求卡片

1. **用户发起**：在「我的问题」的问题详情里点「取材」，选目录（系统文件夹选择器）、填 URL 或搜索主题、决定是否联网、写一句目的。提交即视为批准，直接开始取材。
2. **Agent 提议**：普通对话里 Agent 发现工作区缺材料时调用 `curation.request`（非阻塞，像 `user.ask` 一样立刻结束本轮），写明想读的目录、URL / 搜索主题、是否需要联网、理由、服务哪个问题。对话侧栏出现取材请求卡片，用户可以改范围后批准，或拒绝。

若请求的目录都在仍有效的授权内（授权时长为「本会话」或「本问题」）且联网符合设置，Agent 的请求自动批准并开始；卡片照常显示，用户可以取消。

## 3. 取材线程

- **独立会话**：沿用「问小π这一步」的做法，取材用独立的会话键和一次性线程（`ephemeral`），不碰主对话线程，也不重启主对话的常驻进程。
- **权限配置**（Codex permission profile，按线程生效）：读工作区、批准的目录、skill 目录；只写 scratch；`network.enabled` 与内置网页搜索（`web_search = "live"`）只在批准联网时打开。
- **OpenCode**：没有操作系统沙箱，原生读工具仍由审批层按路径放行（批准的目录加入 `read_roots`）；shell 继续禁止；批准联网时把 `webfetch` / `websearch` 从 `deny` 改为 `allow`。
- **工具**：只读的 Mathscape 工具（`workspace.search`、`material.read`、`material.grep`、`graph.get`、`inquiry.list`）加 `ingest.propose`；不挂 `propose_changes`、`scene.propose`、`user.ask`、`curation.request`。
- **上下文**：`[mathscape.curation]` 带请求范围、问题（原话、精确问法、主模式）、清单上限和纪律（只挑回答这个问题需要的材料、写清理由与重点范围、不复述内容当来源）。
- **`ingest.propose`**：提交取材清单，每项是 `file`（批准目录内的绝对路径）或 `url`（仅批准联网时），附理由与可选的重点范围（标题或行号）。服务端校验路径确在批准目录内、文件存在且不超上限、类型受支持；URL 必须是公网 http(s)。重复调用替换本次请求的清单。

## 4. 入库

清单在卡片里逐条勾选后「导入所选」，Desktop 按类型走现有管线：

| 类型 | 管线 |
|---|---|
| `.md` / `.markdown` | Managed Markdown 导入 |
| `.pdf` | PDF 导入 |
| 网页 URL | 静态网页快照 |
| 代码与纯文本（`.py`、`.rs`、`.ts`、`.json`、`.toml`、`.yaml`、`.tex`、`.txt`、`.ipynb` 等） | **新增纯文本 / 代码快照**：包成 Managed Markdown（标题 + 来源说明 + 围栏代码块，`.ipynb` 按单元格展开），原文件路径、哈希与行号偏移记在出处详情里 |

入库记出处（`user_import`，详情含取材请求、原路径或 URL），并按服务的问题记录；之后可以用零 token 的章节骨架入图。

## 5. 核实结果（2026-12-10）

1. **权限按线程生效**：Codex 0.166.0 的 `thread/start` 接受线程级 `config`，同一个 app-server 里两个线程分别报告 `activePermissionProfile = ms-session` 与 `ms-curation`，后者 `networkAccess: true`、前者 `false`。`turn/start` 只能覆盖旧式 `sandboxPolicy`，而且会延续到后续轮次并压过 permission profile，所以取材用独立线程。
2. **shell 本来就能用**：现有沙箱轮次里 Codex 的 shell 命令在操作系统沙箱内直接执行（会话 `sbx-20261101T235040-bc83e994` 里 160 次、151 次成功），审批适配器只拒绝提权请求。用 `codex sandbox -P` 验证：批准目录可读、范围外 `Operation not permitted`、只写 scratch；`network.enabled = true` 时 `curl https://example.org` 返回 200，未开时无法解析域名。注意：`:minimal` 不含 `/opt/homebrew`，取材线程如需 Homebrew 的 `rg` 要把它加入只读目录。
3. **OpenCode**（Desktop 附带的 CLI 2.3.0，ACP）：`session/new` 时注入的权限配置生效；读文件按路径发起审批；`bash: deny` 时模型拿不到 shell 工具；`webfetch: allow` 时直接抓取 `https://example.org` 成功。现有适配器文档按 1.19.6 写成，2.3.0 中 shell 的权限动作名为 `shell`（`bash` 规则会映射过去）。

## 6. 切片

| 切片 | 内容 |
|---|---|
| A | 设置项（联网、授权时长、上限）；纯文本 / 代码快照导入器 |
| B | 取材请求：存储、`curation.request`、用户发起表单、请求卡片与批准 / 拒绝、授权与自动批准 |
| C | 取材线程：权限配置（含联网与 OpenCode 调整）、`[mathscape.curation]`、`ingest.propose` |
| D | 取材区（自动放入、移除、重试）与手动登记为来源材料（见 §9） |

## 7. 非目标

- 不做常驻爬虫或网页订阅；网页仍按抓取时刻冻结。
- 取材线程不写地图；材料入库后由普通对话扩图并走提案审核。
- 不在取材里放开写权限，也不放开 OpenCode 的 shell。

## 8. 实现记录（2026-12-10）

- 设置：工作区设置新增取材联网（默认允许）、目录授权时长（默认仅本次）、单次清单条数（默认 30）、单文件上限（默认 8 MiB）。
- 存储：`migrations/0031_curation.sql`（schema 31）新增 `curation_requests`、`curation_items`、`curation_grants`（「本问题」授权；「本会话」授权留在 Desktop 内存）。`crates/mathscape-store-sqlite/src/curation.rs` 校验目录（绝对路径、无 `..`、不可为根目录）与公网 http(s) 网址，清单只在运行中可替换，已入库条目保留。
- MCP（`mathscape-mcp/27`）：`curation.request`（普通轮次，非阻塞，同时只能有一个待批准请求）与 `ingest.propose`（仅取材轮次；路径须在批准目录内且类型受支持，网址须已批准联网，被拒条目带诊断）。`ingest.propose` 不挂在普通沙箱轮次。
- 取材线程：`apps/mathscape-desktop/src/sandbox_dialogue/curation.rs`，独立的一次性会话；Codex 权限配置按批准范围生成，联网时打开 `network.enabled` 与 `web_search = "live"`；OpenCode 联网时放开 `webfetch` / `websearch`，shell 仍禁止；`rg` 所在目录加入只读目录。普通轮次结束后检查 Agent 的待批准请求，授权覆盖的自动开始。
- 入库：`apps/mathscape-desktop/src/curation_import.rs` 重新检查路径仍在批准目录内，按类型走 Managed Markdown、PDF、网页快照与新的纯文本 / 代码快照（`import_text_snapshot`，围栏代码块、`.ipynb` 按单元格展开），出处详情记录取材请求、条目、原路径或网址与问题。
- 前端：问题详情里的「取材」表单（选目录、网址 / 搜索主题、联网、目的）；对话下方的取材卡片（Agent 请求可改范围后批准或拒绝、运行中显示最近工具步骤并可停止、完成后勾选清单导入）；设置页的取材策略。
- skill v0.10.0 §4.6。

## 9. 修订：取材区代替直接入库（2026-12-11）

回归发现首版把取材结果直接登记成了来源材料，地图上堆满了网页碎片；这不是本意（用户 2026-12-11）。修订后：

- **取材区**：取材轮次结束后，Desktop 自动把清单里的每一项从原路径 / 网址取回，存到工作区的 `shelf/<请求>/NN-名字` 下（每次最多并发 3 项，卡片显示「正在放入取材区… k/n」）。网页存成可读的 Markdown（图片只留替代文字），JSON / 文本 / 代码 / Markdown / PDF 按原样保存；GitHub `blob` 链接改取原始文件。取材区文件不上地图、不进材料列表。
- **Agent 访问**：工作区本来就在对话线程的只读范围内；每轮 `<mathscape_turn_context>` 带 `[mathscape.shelf]` 列出取材区文件（路径、来源、理由、服务的问题、是否已登记），Agent 用自己的 shell / 文件工具读取（决定：shell 与 harness 原生工具都可用）。
- **登记为来源材料**：只能由用户在卡片里逐项手动登记（决定），走原有的不可变管线并记录出处；取材区文件不能直接作为提案证据。
- **移除与重试**：用户可以从取材区移除某项（删除文件，已登记的来源材料保留）；失败的条目可以重试。
- **取材记录**：卡片「收起」后仍可在「取材记录（n）」里找到并重新展开。
- **移出地图**：地图上材料节点的右键菜单新增「移出地图」；材料内容保留，只是不再出现在地图和材料列表里，在地图空白处右键可以全部恢复。仍被地图对象引用（内容单元、来源范围、证据）的材料不能移出。`migrations/0032_curation_shelf.sql`（schema 32）新增取材区字段与 `hidden_materials`。
