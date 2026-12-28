<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/readme-lockup-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/brand/readme-lockup-light.svg">
    <img src="docs/assets/brand/readme-lockup-light.svg" alt="Mathscape" width="300">
  </picture>
</p>

<h3 align="center">理解不能代劳，只能一遍遍写出来。</h3>

<p align="center">
  面向艰深数学与理论阅读的本地优先笔记与可追溯知识地图。<br>
  把原文、手写推导、向 AI 抛出的疑问，以及你亲自核对过的概念联系留在同一份本地档案里。
</p>

<p align="center">
  <a href="https://github.com/xiaoniaoyouhuajiang/Mathscape/releases">下载安装</a> ·
  <a href="#工作方式">工作方式</a> ·
  <a href="#快速开始">快速开始</a> ·
  <a href="#文档导航">文档</a> ·
  <a href="CONTRIBUTING.md">贡献</a> ·
  <a href="README.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/xiaoniaoyouhuajiang/Mathscape/actions/workflows/ci.yml"><img src="https://github.com/xiaoniaoyouhuajiang/Mathscape/actions/workflows/ci.yml/badge.svg" alt="CI 状态"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="协议：Apache 2.0"></a>
  <img src="https://img.shields.io/badge/status-experimental-d6b875" alt="状态：实验阶段">
</p>

<p align="center">
  <img src="docs/assets/mathscape-hero.zh-CN.png" alt="Mathscape — AI 能给答案。想通的是你。概念插画：深色人像轮廓中，学习者弯腰亲手放上断桥缺少的石块。" width="100%">
</p>

---

## 工作方式

花哨的动画和流畅的聊天摘要，不会让理解突然起飞。面对真正艰深的数学与理论，理解只能在你自己阅读、推演、做题、提问、整理，并不断重复这个过程时慢慢长出来。

Mathscape 本质上是一把服务于这个循环的**本地记录工具**：

1. **读原文** — PDF 与 Markdown 留在本地（按需调用 **Marker 2.x** 转换页段）。每一条笔记与引用都锚定到精确字节区间和页码，不依赖含糊摘要。
2. **动手写** — 在虚拟化无边手稿画布（纸面或黑板模式）上亲自推演、做题、犯错，也可经局域网配对平板（**InkPad**）离线书写与同步。
3. **卡住再问** — 需要时借助**小π**（接入本机 **Codex** 或 **OpenCode** CLI）及可选的 **SageMath/SymPy**、**Lean 4** 工具要一句提示、找一个反例或验算一步，而不是让它替你思考。
4. **审阅后入账** — AI 拟定的定义、跨书对齐和边界条件全部先作为待审草案；你对照原文改过、确认后，才写入自己的知识地图。
5. **隔天能接上** — 几天或几周后回到任意节点，能直接追回当时的书页、手写笔迹以及最初触发它的那个问题。

> **当前处于实验阶段。** 接受一条提案只代表你此刻的判断，不代表形式化数学证明。端到端自动化 Lean 证明编排尚未实现。

## 真实工作台

<p align="center">
  <img src="docs/assets/screenshots/real-study-reader-ink-pi.png" alt="Mathscape 真实学习实录：左侧精读教材习题与 PDF 原文定位，中间为平板镜像黑板手写推导，右侧与小π辨析几何直觉与代数结构。" width="100%">
  <br><em>真实学习实录 — 左侧精读教材习题与原文定位，中间经平板镜像在黑板手稿中推导，右侧与小π辨析几何直觉与代数结构。</em>
</p>

<p align="center">
  <img src="docs/assets/screenshots/real-map-inspector-sage.png" alt="Mathscape 真实知识地图：左侧关联习题节点与个人手稿尝试，中间检查器直连教材原页，右侧展示 SageMath 精确符号验算回执（23/23 断言通过）与交互式图解。" width="100%">
  <br><em>真实知识地图 — 左侧关联习题节点与手稿尝试，中间检查器直连教材原页，右侧呈现 SageMath 精确符号验算回执（23/23 断言通过）与交互式图解。</em>
</p>

<details>
<summary><strong>查看更多高清视角、实机录屏与架构闭环图</strong></summary>
<br>

#### 实机录屏（GIF）

- **对照原文审阅入图与地图回跳** — 打开待审提案、核对 KaTeX 原文、接受入图并从节点跳回阅读器：
  <p align="center"><img src="docs/assets/demos/demo-02-review-to-map.gif" alt="地图联动审阅与回跳原文演示" width="100%"></p>
- **黑板无边手稿与参考摘录** — 在黑板画布手写推导，配合小π点拨与参考摘录：
  <p align="center"><img src="docs/assets/demos/demo-03-ink-and-assets.gif" alt="黑板手稿与参考摘录演示" width="100%"></p>
- **可选计算探针与 3D 检查** — 验证猜想时调用 Sage 符号回执与参数交互场景：
  <p align="center"><img src="docs/assets/demos/demo-01-pi-math-tools.gif" alt="Sage 符号验算与三维正交投影场景演示" width="100%"></p>

#### 更多高清工作台截图（2880 × 1800）

| 地图联动分屏提案审核 | 暖宣手稿工作台 |
| --- | --- |
| <img src="docs/assets/screenshots/03-review-map-linked.png" alt="地图联动分屏提案审核" width="100%"> | <img src="docs/assets/screenshots/01-workbench-parchment.png" alt="暖宣手稿工作台" width="100%"> |
| **曜石深蓝工作台** | **黑板无边手稿与参考入口** |
| <img src="docs/assets/screenshots/02-workbench-obsidian.png" alt="曜石深蓝工作台" width="100%"> | <img src="docs/assets/screenshots/05-ink-blackboard-and-assets.png" alt="黑板无边手稿画布" width="100%"> |
| **Markdown 阅读器与学习路线** | **3D 数学场景与符号探针** |
| <img src="docs/assets/screenshots/06-reader-route-and-claims.png" alt="Markdown 阅读器与学习路线" width="100%"> | <img src="docs/assets/screenshots/04-interactive-math-tools.png" alt="3D 场景与 Sage 符号探针" width="100%"> |

*另附：[青岩静夜工作台](docs/assets/screenshots/07-workbench-slate.png) · [三套主题总览图](docs/assets/screenshots/00-theme-showcase.png)。*

#### 核心架构与认识论边界

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/diagrams/architecture-loop-dark.zh-CN.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/diagrams/architecture-loop.zh-CN.png">
    <img src="docs/assets/diagrams/architecture-loop.zh-CN.png" alt="Mathscape 四阶段认识论闭环：本地材料与手稿 → 小π工作区与工具 → 确定性校验与人工审阅 → 可追溯 EMIR 知识地图。" width="100%">
  </picture>
</p>

</details>

## 快速开始

### 1. 安装并体验内置只读教程

从 [Releases 页面](https://github.com/xiaoniaoyouhuajiang/Mathscape/releases)下载 Linux `.deb`、macOS `.dmg` 或 Windows 安装包。

打开后点击右上角 **帮助（`?`）**，无需配置任何大模型或外部工具，即可体验两集**只读交互教程**（不修改个人工作区）：

- **教程（一）**：《两本书讲的是不是同一个东西？》（双教材 Fibonacci 对照）
- **教程（二）**：《退化边界与换一种表示》（形式幂级数 vs 实数收敛域）

顶栏 `中 / EN` 按钮可切换中英文界面（英文翻译持续按模块补齐）。

### 2. 按需接入本地工具

<p align="center">
  <img src="docs/assets/mathscape-tools.zh-CN.png" alt="Mathscape — 站在巨人的肩膀上。Lean 4 · mathlib · SageMath · Marker · LLM。" width="100%">
</p>

阅读、手稿与地图均可完全离线使用；需要 AI 或计算引擎时按需接入——Mathscape 不捆绑第三方模型，默认不上传工作区材料：

| 可选工具 | 用途 | 接入方式 |
| --- | --- | --- |
| **Codex / OpenCode** | 驱动小π的本地 CLI（`codex app-server` 隔离最强；OpenCode ACP 通过审批层校验路径并禁用 shell/联网）。 | 本机安装登录后在小π菜单选用；也可在**设置**页配置直连 LLM API（密钥存系统钥匙串，不入 SQLite）。 |
| **Marker 2.x** | 按页段将 PDF 转为受管 Markdown。 | 运行 `scripts/install/marker.sh` 或设置 `MATHSCAPE_MARKER_EXECUTABLE`；权重已缓存时可设 `HF_HUB_OFFLINE=1`。 |
| **SageMath / SymPy** | 常驻符号/数值探针，内置浮点污染告警与不可变验算回执。 | 自动探测，或设置 `MATHSCAPE_SAGE_BINARY` / `MATHSCAPE_SAGE_PYTHON`。 |
| **Lean 4 / mathlib + Loogle** | 早期可用的 `mathlib.search` 与隔离 scratch `lean.check`。 | 设置 `MATHSCAPE_LEAN_PROFILE_ROOT`（或 `MATHSCAPE_LEAN_PROJECT` / `MATHSCAPE_LEAN_EXECUTABLE`）。 |
| **平板 InkPad** | 内置局域网 HTTPS/WSS 服务，支持手写笔离线队列与持久同步。 | 打开任意手稿 → **平板书写**（默认端口 `1443`）并扫码配对。 |

### 3. 从源码运行

需要 **Rust 1.99.1**（最低 `1.92`，`edition = "2024"`）与 **Node.js 24**（与 [CI](.github/workflows/ci.yml) 一致），以及对应系统的 [Tauri v2 平台依赖](https://v2.tauri.app/start/prerequisites/)。

```sh
npm --prefix frontend install
npm --prefix frontend run tauri:dev:local_1
```

开发数据保存在已被 Git 忽略的 `.mathscape-dev/workspace/`。普通 `tauri:dev` 使用系统应用数据目录，也可用 `MATHSCAPE_WORKSPACE_ROOT` 指定路径。

<details>
<summary><strong>Marker 2.x 启动变量与协议说明</strong></summary>

```sh
MATHSCAPE_MARKER_EXECUTABLE=/absolute/path/to/marker/bin/marker_single \
  npm --prefix frontend run tauri:dev:local_1
```

详见 [scripts/install/README.md](scripts/install/README.md)。Mathscape **不分发 Marker**：[Marker 2.x](https://pypi.org/project/marker-pdf/) 代码采用 Apache-2.0，模型权重单独采用带使用限制的 modified AI Pubs Open Rail-M 协议。

</details>

## 文档导航

| 主题 | 文档 |
| --- | --- |
| 目标、模块边界与当前能力 | [架构与当前能力](docs/architecture.md) |
| 超图、EMIR 分层与可信不变量 | [数据模型与不变量](docs/data-model.md) |
| SQLite 存储、平板 Ink、Sage、Lean 与 Marker | [存储与集成](docs/storage-and-integrations.md) |
| 多 worktree 开发、测试与 CI | [开发与验证](docs/development.md) |
| 公开体验版里程碑与待验门禁 | [首发路线图](docs/roadmap.md) · [开发清单](docs/backlog.md) |
| 设计提案与推进状态 | [提案索引](docs/proposals/README.md) |
| 视觉资产目录与 Studio 出处 | [视觉资产目录](docs/assets/README.md) |

<details>
<summary><strong>仓库结构与常用检查</strong></summary>

```text
apps/        桌面 Tauri 应用（mathscape-desktop）与 CLI（mathscape-cli）
crates/      Rust 内核、SQLite 存储、图与查询、Agent/MCP、Sage、Lean、Scene、PDF、Ink
frontend/    TypeScript 前端（Cytoscape 地图、KaTeX 阅读器、Three.js 场景、无边手稿、InkPad）
prompts/     有版本的 LLM prompt 与结构化输出契约
skills/      工作区 Agent Skill 包（mathscape-worknet）
migrations/  顺序递增的 SQLite schema migration
docs/        工程文档、设计提案与视觉素材
fixtures/    双教材 EMIR 只读教程夹具
testdata/    默认测试使用的轻量固定材料
```

```sh
cargo check --workspace
cargo test --workspace
npm --prefix frontend run typecheck
npm --prefix frontend run test:unit
```

Playwright 测试套件与 `pad:build` 见 [docs/development.md](docs/development.md)。

</details>

## 参与贡献与开源协议

较大改动请先阅读 [CONTRIBUTING.md](CONTRIBUTING.md) 与 [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) 并在 issue 讨论；安全问题走 [SECURITY.md](SECURITY.md)。

本项目采用 [Apache-2.0 协议](LICENSE)（版权声明见 [NOTICE](NOTICE)）。视觉资产清单与 `mathscape-studio` 出处见 [docs/assets/README.md](docs/assets/README.md)。
