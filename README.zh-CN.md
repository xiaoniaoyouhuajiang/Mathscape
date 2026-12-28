<p align="center">
  <img src="docs/assets/mathscape-hero.zh-CN.png" alt="Mathscape 数学景观：展开的数学图册化作折纸山峦，左峰金星点亮的七星 M 形星路贯穿山脊。此图为概念插画，非应用截图。" width="100%">
</p>

<h1 align="center">Mathscape · 数学景观</h1>

<p align="center">
  <strong>面向数学的本地优先 Agent 笔记与可追溯知识景观。</strong><br>
  阅读原文，与小π推演，审阅后再写入自己的数学地图。
</p>

<p align="center">
  <a href="https://github.com/xiaoniaoyouhuajiang/Mathscape/actions/workflows/ci.yml"><img src="https://github.com/xiaoniaoyouhuajiang/Mathscape/actions/workflows/ci.yml/badge.svg" alt="CI 状态"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="协议：Apache 2.0"></a>
  <img src="https://img.shields.io/badge/status-experimental-d6b875" alt="状态：实验阶段">
</p>

<p align="center">
  <a href="README.md">English</a> ·
  <a href="#为什么是-mathscape">为什么选它</a> ·
  <a href="#实机交互演示">实机演示</a> ·
  <a href="#核心架构与认识论闭环">核心架构</a> ·
  <a href="#快速开始">快速开始</a> ·
  <a href="#文档导航">文档</a> ·
  <a href="CONTRIBUTING.md">贡献</a>
</p>

---

## 数学本就相连，阅读不必孤立。

一本书里的定义，另一篇论文里的证明，还有那条代值时差点忽略的收敛边界。

Mathscape 是面向数学学习者和研究者的**本地优先桌面工作区**，目标是将散落的数学材料转成**可追溯的超图**：把定义、定理、推导手稿与跨教材关联组织在同一张地图上，并始终保留回溯到原文的精确锚点，而不是把思考埋进一条不断滚动的聊天记录。

**以来源为依据，让 AI 提议，由人来审核。** 工作区助手**小π**可以提供不泄题引导、运行符号计算探针、生成交互式 2D/3D 场景并拟定结构化变更提案，而确定性校验与人工逐条审核控制地图的每一次写入。**接受一条提案，不等于它已经获得形式化数学验证。**

> **当前处于实验阶段。** 本地材料到来源图、EMIR 语义提案、地图联动分屏审核、小π工作区工具、交互式 2D/3D 数学场景、Sage 探针、无边手稿画布与平板 InkPad 配对均已可用；端到端自动化 Lean 证明编排尚未完成。页首宣发图是概念插画，并非应用截图。

## 为什么是 Mathscape？

| 常见工作方式 | 遇到严肃数学时的痛点 | Mathscape 的做法 |
| --- | --- | --- |
| **纯聊天式 AI** | 回答随对话滚走，跨书记号容易混用，流畅解释常掩盖遗漏的前提条件。 | **原文锚定 + 审阅入图**：小π的提案附带精确字节位置引用；你对照 KaTeX 原文逐条修改或接受后才写入地图。 |
| **通用双链笔记** | 手动双链难以区分「原文表述」「共享概念」「表示切换边界」和「未清债务」。 | **EMIR 知识地图**：显式区分来源单元、共享数学实体、跨书对齐、表示绑定与未完成 Debt。 |
| **割裂的多套工具** | PDF 阅读器、手写草稿、符号计算器和 3D 画图分散在不同窗口，隔天难以复原上下文。 | **同一本地工作区**：阅读器、无边黑板手稿（+ 平板 InkPad）、Sage/SymPy 探针与交互式 3D/2D 场景共享本地 SQLite 与不可变对象池。 |

## 现在可以做什么

| 带入与精读本地材料 | 与小π一起推演 | 对照原文审阅入图 | 无边黑板与平板手写 |
| --- | --- | --- | --- |
| 本地导入 PDF 与 Markdown，按需调用 **Marker 2.x** 转换页段，支持 KaTeX 渲染、粘性目录与不改原文件的校对叠加层。 | 使用 `/` 数学指令、获取不泄题提示、查看 **SageMath/SymPy** 符号验算回执、操控 **2D/3D 数学场景**并保存分步**学习路线**。 | 先写**共识草稿**，在地图旁分屏对照原文逐条审核或修改小π提案，从任意地图节点一键跳回原始出处。 | 在虚拟化**无边手稿画布**（黑板/纸面主题、套索剪贴）自由推导，或经局域网 HTTPS 配对平板（**InkPad**）离线续写与同步。 |

### 三套桌面主题，同一套可追溯工作区

<p align="center">
  <img src="docs/assets/screenshots/00-theme-showcase.png" alt="Mathscape 桌面端内置三套主题总览：曜石深蓝（左）、暖宣手稿（中）、石板灰蓝（右）。" width="100%">
  <br><em>内置三套主题（曜石深蓝 · 暖宣手稿 · 石板灰蓝）——基于双教材母函数示例工作区真实渲染。</em>
</p>

### 实机交互演示

以下三段均直接录制自 Mathscape 桌面前端真实交互（使用双教材合成示例数据，无脚本重绘界面）：

#### 1. 小π `/` 数学工具：Sage 符号验算与可交互 3D 正交投影场景
<p align="center">
  <img src="docs/assets/demos/demo-01-pi-math-tools.gif" alt="曜石主题实机演示：唤起小π数学工具，查看 Sage 符号验算回执，并实时拖动参数 alpha 与旋转三维正交投影场景。" width="100%">
</p>

#### 2. 地图联动分屏审阅：对照原文 KaTeX → 逐条接受入图 → 节点直跳原文
<p align="center">
  <img src="docs/assets/demos/demo-02-review-to-map.gif" alt="暖宣主题实机演示：打开小π拟定的变更提案，对照原文逐条审核并接受所选条目入图，随后从地图节点跳回 Markdown 原文阅读器。" width="100%">
</p>

#### 3. 黑板无边手稿画布、小π点拨与参考摘录
<p align="center">
  <img src="docs/assets/demos/demo-03-ink-and-assets.gif" alt="黑板无边手稿实机演示：手写等比级数推导、展开小π不泄题点拨表格并查看参考摘录。" width="100%">
</p>

<details>
<summary><strong>展开更多工作区高分截图（6 个核心视角）</strong></summary>
<br>

| 暖宣手稿工作台 | 曜石深蓝星夜工作台 |
| --- | --- |
| <img src="docs/assets/screenshots/01-workbench-parchment.png" alt="暖宣手稿主题：数学地图、节点详情与小π对话停靠栏" width="100%"> | <img src="docs/assets/screenshots/02-workbench-obsidian.png" alt="曜石深蓝主题：数学地图、节点详情与小π对话停靠栏" width="100%"> |
| **地图联动分屏提案审核** | **交互式 3D 数学场景与符号探针** |
| <img src="docs/assets/screenshots/03-review-map-linked.png" alt="宽屏地图联动分屏审核界面与 KaTeX 单元原文对照" width="100%"> | <img src="docs/assets/screenshots/04-interactive-math-tools.png" alt="曜石主题地图配合可拖拽参数的三维正交投影场景" width="100%"> |
| **黑板无边手稿与参考入口** | **Markdown 阅读器与已存学习路线** |
| <img src="docs/assets/screenshots/05-ink-blackboard-and-assets.png" alt="黑板无边画布上的粉笔推导、参考入口与小π停靠栏" width="100%"> | <img src="docs/assets/screenshots/06-reader-route-and-claims.png" alt="Markdown KaTeX 原文阅读器、节点详情与分步学习路线" width="100%"> |

*另附第三套主题全貌：[石板灰蓝主题工作台截图](docs/assets/screenshots/07-workbench-slate.png)。*

</details>

## 核心架构与认识论闭环

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/diagrams/architecture-loop-dark.zh-CN.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/diagrams/architecture-loop.zh-CN.png">
    <img src="docs/assets/diagrams/architecture-loop.zh-CN.png" alt="Mathscape 四阶段认识论闭环：本地材料与手稿 → 小π工作区与工具 → 确定性校验与人工审阅 → 可追溯 EMIR 知识地图。" width="100%">
  </picture>
</p>

1. **导入与落笔**：将 PDF、Markdown、网页快照与无边手稿快照纳入按内容寻址的本地对象池与 SQLite。
2. **阅读与探索**：在阅读器与手稿中提出困惑，借助小π获取不泄题提示或取材辅助，运行可选 Sage/SymPy 或 Lean/mathlib 工具，并操控交互式 2D/3D 场景。
3. **审核与登记**：AI 产出的来源单元、共享实体、对齐线、Debt 与表示绑定均先暂存为提案，经确定性校验并由你核对、按需修改后才写入权威库。
4. **漫游与回溯**：在 EMIR 知识地图中探索跨教材联系，随时一键跳回原始页码、字节区间、共识草稿或最初触发该记录的问题。

**EMIR 语义写路径**支持共享实体、局部证明上下文、对齐线、推理/运输/宏关系、Debt、表示核/表示绑定与方言作用域的提案、接受前修订与人工接受。接受**不会提升数学可信状态**。

**尚未端到端实现**：自动化 Lean 证明编排与完整自动化 R/D/T/X 证明综合。精确实现边界详见[架构与当前能力](docs/architecture.md)。

## 快速开始

### 1. 零配置先逛一遍内置交互教程

带版本 tag 的发布会在 [Releases 页面](https://github.com/xiaoniaoyouhuajiang/Mathscape/releases)提供 Linux `.deb`、macOS `.dmg` 和 Windows NSIS 安装包。

打开桌面端后，点击右上角 **帮助（`?`）**，**无需配置任何大模型或外部工具**即可运行两集只读交互教程（不写入个人工作区）：

- **教程（一）**：《两本书讲的是不是同一个东西？》（双教材 Fibonacci 对照与地图浏览）
- **教程（二）**：《退化边界与换一种表示》（双教材母函数形式幂级数 vs 实数收敛边界）

> **界面语言说明**：当前桌面界面以简体中文（`zh-CN`）为源语言，英文界面（`en`）正按模块逐步补齐。

### 2. 按需接入本地 Agent 与数学工具

阅读、无边手稿与地图浏览均可纯离线使用；需要小π对话或计算/转换引擎时再按需接入——**Mathscape 不捆绑第三方模型，默认不上传工作区材料**：

| 可选集成 | 用途与边界 | 接入方式 |
| --- | --- | --- |
| **小π工作区 Agent** | 复用用户本机登录：支持 **Codex**（`codex app-server`，隔离最强）与 **OpenCode**（ACP 协议，审批层路径检查，禁用 shell/联网，系统隔离弱于 Codex）。 | 本机安装并登录 `codex` 或 `opencode` 后，在小π运行器菜单选择即可；也可在桌面**设置**页配置直连 LLM API（密钥存系统钥匙串，不进 SQLite）。 |
| **Marker 2.x（PDF 转 Markdown）** | 按页段将扫描版或公式密集的 PDF 转为受管 Markdown。 | 运行 `scripts/install/marker.sh`（自动探测默认 venv）或设置 `MATHSCAPE_MARKER_EXECUTABLE`；权重已缓存时可加 `HF_HUB_OFFLINE=1`。 |
| **SageMath / SymPy** | 常驻计算探针，提供符号/数值抽查、浮点污染告警与不可变验算回执。 | 自动探测 `PATH` 与常见安装位置，也可用 `MATHSCAPE_SAGE_BINARY` / `MATHSCAPE_SAGE_PYTHON` 指定。 |
| **Lean 4 / mathlib + Loogle** | 早期可用的 `mathlib.search` 与隔离 scratch `lean.check` MCP 工具（尚未形成自动证明编排）。 | 通过 `MATHSCAPE_LEAN_PROFILE_ROOT`（或 `MATHSCAPE_LEAN_PROJECT` / `MATHSCAPE_LEAN_EXECUTABLE`）指定受管 profile。 |
| **平板手写 InkPad** | 内置局域网 HTTPS/WSS 服务，支持 iPad / Android 手写笔离线队列与持久同步。 | 在任意手稿页点 **平板书写**（默认端口 `1443`），按向导安装本地证书并扫码配对。 |

### 3. 从源码编译运行

#### 环境要求

- **Rust 1.99.1** 与 **Node.js 24**（含 npm），与 [CI](.github/workflows/ci.yml) 一致。工作区声明的最低 Rust 版本为 `1.92`（`edition = "2024"`）。
- 对应操作系统的 [Tauri v2 平台依赖](https://v2.tauri.app/start/prerequisites/)。

#### 本地开发启动

在仓库根目录的 POSIX shell 中运行：

```sh
npm --prefix frontend install
npm --prefix frontend run tauri:dev:local_1
```

开发数据保存在已被 Git 忽略的 **`.mathscape-dev/workspace/`** 目录，便于检查 SQLite、对象池与调试状态。普通 `tauri:dev` 使用操作系统的应用数据目录，也可通过 `MATHSCAPE_WORKSPACE_ROOT` 指定其他工作区。

<details>
<summary><strong>启用可选的 Marker 2.x PDF 转换</strong></summary>

按[安装指南](scripts/install/README.md)在独立 Python 环境中运行 `scripts/install/marker.sh`，或在启动前指定已安装的 `marker_single` 绝对路径：

```sh
MATHSCAPE_MARKER_EXECUTABLE=/absolute/path/to/marker/bin/marker_single \
  npm --prefix frontend run tauri:dev:local_1
```

选中地图中的 PDF 产物后，可在检查器或阅读器中按连续页码范围触发解析。Mathscape **不分发 Marker**：[Marker 2.x](https://pypi.org/project/marker-pdf/) 代码采用 Apache-2.0 协议，模型权重单独采用带使用限制的 modified AI Pubs Open Rail-M 协议。

</details>

## 文档导航

| 你想了解什么 | 从这里开始 |
| --- | --- |
| 项目目标、模块划分与当前实现边界 | [架构与当前能力](docs/architecture.md) |
| 图模型、EMIR 分层与核心不变量 | [数据模型与不变量](docs/data-model.md) |
| SQLite 存储、平板 Ink、Sage、Lean 与 Marker 集成 | [存储与集成](docs/storage-and-integrations.md) |
| 多 worktree 开发、测试入口与 CI/发布流程 | [开发与验证](docs/development.md) |
| 公开体验版里程碑与待验发布门禁 | [首发路线图](docs/roadmap.md) 与 [开发清单](docs/backlog.md) |
| 设计提案与推进状态 | [提案索引](docs/proposals/README.md) |
| 视觉素材、SVG 源文件、演示动图与出处 | [视觉资产目录](docs/assets/README.md) |

<details>
<summary><strong>仓库结构与开发检查</strong></summary>

```text
apps/        桌面 Tauri 应用（mathscape-desktop）与 CLI（mathscape-cli）
crates/      Rust 领域内核、SQLite 存储、图与查询、Agent/MCP、Sage、Lean、Scene、PDF、Ink
frontend/    TypeScript 前端（Cytoscape 地图、KaTeX 阅读器、Three.js 场景、无边手稿、InkPad）
prompts/     有版本的 LLM prompt 与结构化输出契约
skills/      工作区 Agent Skill 包（mathscape-worknet）
migrations/  顺序递增的 SQLite schema migration
docs/        工程文档、设计提案与视觉素材
fixtures/    双教材 EMIR 只读教程夹具（Fibonacci 与母函数）
testdata/    默认测试使用的轻量固定材料
```

大型 PDF 与实验语料位于仓库外部，通过 `MATHSCAPE_CORPUS_ROOT` 定位；默认测试不依赖 API key、真实 Marker 模型或外部语料。

常用本地检查：

```sh
cargo check --workspace
cargo test --workspace
npm --prefix frontend run typecheck
npm --prefix frontend run test:unit
```

定向测试、Playwright 套件与前置条件（包括用 `npm --prefix frontend run pad:build` 构建 InkPad）见[开发指南](docs/development.md)。

</details>

## 参与贡献

欢迎一起探索更可追溯的数学工作方式。请先阅读[贡献指南](CONTRIBUTING.md)与[行为准则](CODE_OF_CONDUCT.md)，较大的改动请先通过 issue 讨论。安全问题请按[安全策略](SECURITY.md)反馈。

## 开源协议

Mathscape 采用 [Apache-2.0 协议](LICENSE)，版权声明见 [NOTICE](NOTICE)。可编辑的宣发图、架构图、小π矢量与实机演示素材清单见 [docs/assets/README.md](docs/assets/README.md)。
