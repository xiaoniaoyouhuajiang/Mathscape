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
  <a href="#现在可以做什么">当前能力</a> ·
  <a href="#实机交互演示">实机演示</a> ·
  <a href="#核心架构与认识论闭环">核心架构</a> ·
  <a href="#快速开始">快速开始</a> ·
  <a href="#文档导航">文档</a> ·
  <a href="CONTRIBUTING.md">贡献</a>
</p>

---

## 数学本就相连，阅读不必孤立。

一本书里的定义，另一篇论文里的证明，还有那条代值时差点忽略的收敛边界。

Mathscape 是面向数学学习者和研究者的**本地优先桌面工作区**，目标是将散落的数学材料转成**可追溯的超图**：把定义、定理、推导手稿与跨教材关联组织在同一张地图上，并始终保留回溯到原文的锚点，而不是把思考埋进一条不断滚动的聊天记录。

**以来源为依据，让 AI 提议，由人来审核。** 工作区助手**小π**可以做不泄题引导、调起符号计算与交互式数学场景并拟定变更提案，而确定性校验与人工逐条审核控制地图的每一次写入。**接受一条提案，不等于它已经获得形式化数学验证。**

> **当前处于实验阶段。** 材料到来源图、地图联动分屏审核、小π工作区工具、交互式 2D/3D 场景以及无边手稿画布均已可用；但这不等于完整数学理解或自动证明验证已经实现。页首宣发图是概念插画，并非应用截图。

## 现在可以做什么

| 带入本地材料 | 与小π一起推演 | 对照原文审阅入图 | 无边黑板与多主题 |
| --- | --- | --- | --- |
| 本地导入 PDF 与 Markdown，按需调用 Marker 转换，支持 KaTeX 渲染与粘性目录阅读。 | 不泄题引导提问、运行 Sage 符号探针、操控交互式 2D/3D 数学场景并跟踪学习路线。 | 在地图旁分屏逐条审核 AI 提案、核对原文选区，从任意节点一键跳回原始出处。 | 在无边手稿画布（含黑板模式与平板 InkPad 配对）自由推演，并挂载摘录参考。 |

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

#### 3. 黑板无边手稿画布、小π点拨与摘录参考
<p align="center">
  <img src="docs/assets/demos/demo-03-ink-and-assets.gif" alt="黑板无边手稿实机演示：手写等比级数推导、展开小π不泄题点拨表格并挂载摘录参考。" width="100%">
</p>

<details>
<summary><strong>展开更多工作区高分截图（6 个核心视角）</strong></summary>
<br>

| 暖宣手稿工作台 | 曜石深蓝星夜工作台 |
| --- | --- |
| <img src="docs/assets/screenshots/01-workbench-parchment.png" alt="暖宣手稿主题：数学地图、节点详情与小π对话停靠栏" width="100%"> | <img src="docs/assets/screenshots/02-workbench-obsidian.png" alt="曜石深蓝主题：数学地图、节点详情与小π对话停靠栏" width="100%"> |
| **地图联动分屏提案审核（PR #154）** | **交互式 3D 数学场景与符号探针** |
| <img src="docs/assets/screenshots/03-review-map-linked.png" alt="宽屏地图联动分屏审核界面与 KaTeX 单元原文对照" width="100%"> | <img src="docs/assets/screenshots/04-interactive-math-tools.png" alt="曜石主题地图配合可拖拽参数的三维正交投影场景" width="100%"> |
| **黑板无边手稿与本稿参考** | **Markdown 阅读器与已存学习路线** |
| <img src="docs/assets/screenshots/05-ink-blackboard-and-assets.png" alt="黑板无边画布上的粉笔推导、本稿参考入口与小π停靠栏" width="100%"> | <img src="docs/assets/screenshots/06-reader-route-and-claims.png" alt="Markdown KaTeX 原文阅读器、节点详情与分步学习路线" width="100%"> |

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

1. **导入与落笔**：将 PDF、Markdown 与无边手稿快照纳入不可变的本地工作区对象池。
2. **阅读与探索**：在阅读器与手稿中提出困惑，借助小π获取不泄题提示、运行可选 Sage/Lean 工具或操控 2D/3D 场景。
3. **审核与登记**：AI 产出的来源单元、语义对齐、Debt 与表示绑定均先暂存为提案，对照原文人工确认后才写入权威库。
4. **漫游与回溯**：在 EMIR 知识地图中探索跨教材联系，随时一键跳回原始页码、段落或最初触发该记录的问题。

首条 **EMIR 语义工作流**支持共享对象、对齐线、Debt、表示核/表示绑定与最小 DialectScope 的提案、人工接受，以及地图 / 学习视图。接受**不会提升可信状态**。

**尚未端到端实现**：完整证明工作流、完整 R/D/T/X 构建和自动化 Lean 编排。实现边界详见[架构与当前能力](docs/architecture.md)。

## 快速开始

### 环境要求

- **Rust 1.99.1** 与 **Node.js 24**（含 npm），与 [CI](.github/workflows/ci.yml) 一致。工作区声明的最低 Rust 版本为 1.92。
- 对应操作系统的 [Tauri 平台依赖](https://v2.tauri.app/start/prerequisites/)。
- 可选的 PDF 转换工具：独立 Python 环境中的 **Marker 2.x**，参见[安装指南](scripts/install/README.md)。

### 启动桌面应用

带版本 tag 的发布会在 [Releases 页面](https://github.com/xiaoniaoyouhuajiang/Mathscape/releases)提供 Linux `.deb`、macOS `.dmg` 和 Windows 安装包。从源码运行时，在仓库根目录的 POSIX shell 中运行：

```sh
npm --prefix frontend install
npm --prefix frontend run tauri:dev:local_1
```

开发数据保存在已被 Git 忽略的 **`.mathscape-dev/workspace/`** 目录，便于检查 SQLite、对象池与调试状态。普通 `tauri:dev` 使用操作系统的应用数据目录，也可通过 `MATHSCAPE_WORKSPACE_ROOT` 指定其他工作区。

<details>
<summary><strong>启用可选的 Marker PDF 转换</strong></summary>

启动前，将 `MATHSCAPE_MARKER_EXECUTABLE` 设置为自己安装的 `marker_single` 的绝对路径：

```sh
MATHSCAPE_MARKER_EXECUTABLE=/absolute/path/to/marker/bin/marker_single \
  npm --prefix frontend run tauri:dev:local_1
```

应用会使用该环境的 Python 探测 `marker-pdf` 版本，当前固定 profiles 支持 Marker 2.x。选中材料图中的 PDF Artifact 后，可在右栏触发连续页码范围解析。

Mathscape **不分发 Marker**。[Marker 2.x](https://pypi.org/project/marker-pdf/) 的代码采用 Apache-2.0 协议，模型权重单独采用带使用限制的 modified AI Pubs Open Rail-M 协议。

</details>

## 文档导航

| 你想了解什么 | 从这里开始 |
| --- | --- |
| 项目目标与当前实现 | [架构与当前能力](docs/architecture.md) |
| 图模型与核心约束 | [数据模型与不变量](docs/data-model.md) |
| 持久化与外部工具 | [存储与集成](docs/storage-and-integrations.md) |
| 开发环境与验证方法 | [开发与验证](docs/development.md) |
| 设计提案与推进状态 | [提案索引](docs/proposals/README.md) |
| 视觉素材、SVG 源文件与出处 | [视觉资产目录](docs/assets/README.md) |

<details>
<summary><strong>仓库结构与开发检查</strong></summary>

```text
apps/        桌面应用与 CLI 入口
crates/      Rust 领域内核、存储、查询、图算法与编排
frontend/    嵌入桌面应用的 Web 前端
prompts/     有版本的 LLM prompt 与结构化输出契约
migrations/  SQLite schema migration
docs/        工程文档与视觉素材
testdata/    默认测试使用的轻量固定材料
```

大型 PDF 与实验语料位于仓库外部，通过 `MATHSCAPE_CORPUS_ROOT` 定位；默认测试不得依赖该变量。`testdata/` 只保存足以复现解析和扫描行为的小型派生产物及其来源摘要。

Rust 工作区检查：

```sh
cargo check --workspace
cargo test --workspace
```

定向测试与前置条件见[开发指南](docs/development.md)，包括全量测试前需要先构建 InkPad。历史工程草案已合并，原文可从 Git 历史查阅；版本化 Prompt、Schema 和回归材料继续保留。

</details>

## 参与贡献

欢迎一起探索更可追溯的数学工作方式。请先阅读[贡献指南](CONTRIBUTING.md)与[行为准则](CODE_OF_CONDUCT.md)，较大的改动请先通过 issue 讨论。安全问题请按[安全策略](SECURITY.md)反馈。

## 开源协议

Mathscape 采用 [Apache-2.0 协议](LICENSE)，版权声明见 [NOTICE](NOTICE)。可编辑的宣发图、架构图、小π矢量与实机演示素材清单见 [docs/assets/README.md](docs/assets/README.md)。
