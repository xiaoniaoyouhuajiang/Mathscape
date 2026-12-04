# SageMath 计算探针与声明式交互数学场景提案 v0.1

状态：开发提案草案，2026-12-04。本文面向 Mathscape 的**中间层数学计算验证**与**高审美交互式可视化/动画渲染**提出架构与契约草案；不直接替代 [Lean 工具契约 v0](../lean-tool-contract.md) 或 EMIR/RDTX 核心规范，实施前需结合本文第 8 节待决项冻结版本化接口。

参考基础：[架构](../architecture.md)、[Lean 工具契约 v0](../lean-tool-contract.md)、[Phase 0 契约](../phase0-contract.md)、[核心工作流基础设施扩展草案 v0.1](core-workflow-foundations-extension-v0.1.md)、外部调研《“解释展开”的引导设计 · 内置数学动画引擎》（2026-10-27）以及与本文配对的[手稿驱动费曼演绎对齐提案 v0.1](ink-feynman-alignment-and-external-ingest-v0.1.md)。

---

## 1. 目标与背景

在真实学习与前沿论文拆解（例如《母函数》习题推导与 MIT CSAIL 博客 *Weight-Space Programming* 的线性代数/概率/凸优化多视角解构）中，Mathscape 暴露出两个结构性空白：

1. **验证光谱「两头重、中间空」**
   - 一端是 LLM 的自然语言与图谱推理：能快速提出假设与跨域联想（如从高代正交投影 $I - vv^\top$ 桥接到凸优化的曲率感知斜投影 $P_M$），但极易产生概念偷换、遗漏退化边界或编造反例；
   - 另一端是 `mathscape-tool-lean`（`lean.check`）：具备内核级证明可信度，但形式化编写门槛与耗时极高，不适合在探索、手稿审债、跨域关联初筛时做秒级快速证伪。
   - **缺口**：缺少一层**秒级符号与数值计算探针（Fast Symbolic & Numerical Oracle）**，既能让 Agent 在向用户抛出断言、反例见证（RDTX `I6` Failure Witness）或跨域关联前自动跑“数学单测”，也能帮用户做可调参数的数学实验。
2. **原生 Notebook 视觉与交互表现力不足，而直接让 Agent 写 Manim 代码过于脆弱**
   - 直接在 SageMath / Jupyter Notebook 中运行数学实验时，终端式 `print(W)` 矩阵输出视觉粗糙，静态图表难以展现矩阵乘法逐列叠加、投影穿透超平面等动态过程；
   - 另一方面，调研实证（TheoremExplainAgent）表明让 Agent 自由编写 Manim Python 代码在零重试下成功率仅 `0%–7%`，渲染 MP4 耗时数十秒且产物为不可交互的死视频；
   - **机会**：Mathscape 本身基于 **Tauri (Rust) + TypeScript/WebView**，且已具备 `katex`、`cytoscape`、`perfect-freehand` 及声明式 `Scene Player`（`frontend/src/sandbox/scene/types.ts`）实践，天然支持**「Headless 计算后端（SageMath）+ 声明式 Scene IR（Rust 校验）+ 前端原生 60fps 交互动画与 Rust Typst 排版」**的算绘彻底解耦架构。

### 1.1 非目标（Non-goals）

- 本提案**不**将 SageMath 安装包打入 Mathscape 分发包（保持外部受管 Profile 自动探测，并提供轻量降级）；
- 本提案**不**把 SageMath 符号/数值探针结果自动升格为 Lean 的 `kernel_verified`，也不允许任何动画或数值实验自动修改 `Alignment` 或 `proof_status` 的正式可信轴；
- 本提案首版**不**引入 Manim 视频渲染管线、复杂 3D 拓扑曲面形变或允许 Agent 在 WebView 中执行任意未受控 JS 代码。

---

## 2. 当前事实与缺口对照

| 能力域 | 当前代码库事实 | 缺口 |
| --- | --- | --- |
| 外部计算后端 | `mathscape-tool-lean` 已冻结受管 Profile 探测、环境指纹、argv-safe 执行与不可变验收回执；`mathscape-resident` 已具备子进程守护（`supervisor.rs` / `child.rs`） | 尚无 `mathscape-tool-sage`；单次 `sage -c` 冷启动耗时约 `10s`，直接按次拉起无法支撑高频探针与交互实验 |
| MCP 校验工具 | `mathscape-mcp/src/tools/` 已有 `lean.rs`、`stage.rs`、`propose.rs`、`ask.rs` | 缺少面向 Agent 的只读符号/数值探针工具 `sage.probe` 与声明式动画提案工具 `scene.propose` / `scene.get` |
| 场景播放器 | `frontend/src/sandbox/scene/types.ts` 已跑通声明式 `ToolScene` 地图回放；`frontend/package.json` 已有 `katex 0.18`、`cytoscape 3.34`、`perfect-freehand 1.2` | 缺少面向数学对象本身的 **Math Scene IR**（矩阵分步高亮、轻 3D 子空间变换、2D 等高线/参数板、证明影片与手稿叠加同步） |
| 出版级排版 | 阅读器使用 `markdown-it + katex`，擅长实时 DOM 渲染 | 缺少离线出版级长文讲义/探针报告导出能力（`typst` Rust crate 尚未接入） |

---

## 3. 设计原则与认识论红线

1. **算绘彻底解耦（Compute vs. Present）**
   - **SageMath 只管算准**：负责精确符号化简、有理矩阵运算、核空间/正交补/SVD、符号微积分与拉格朗日求解、数值反例搜索，并输出纯结构化 JSON（标准 LaTeX 字符串 + 精确坐标/关键帧数组），绝不输出终端 ASCII 排版或静态粗糙位图作为主展示。
   - **前端只管演活**：前端预置少量高质量通用数学可视化原语组件，按已校验的 Scene IR JSON 做 60fps 交互渲染；连续参数滑块（如拖动 $\alpha \in [0, 6]$ 观察向量穿过超平面）在浏览器端直接基于 SageMath 算好的精确基点做实时插值，零往返延迟。
2. **认识论双轴隔离（严守 EMIR §9.1 / RDTX §2.3 / PB-INV-05）**
   - `sage.probe` 产出的回执永远标记为 `computational_probe`（区分 `symbolic_exact` 与 `numerical_sample`），**不得**冒充或提升 `kernel_verified`；
   - 所有 Math Scene 的 `epistemic_status` 严格枚举为 `illustration | numeric_check | sourced_figure`，Rust 校验器硬性拒绝任何声称 `proof` 或 `verified` 的场景提案；UI 播放区常驻「示意 / 计算检验，非形式证明」标签及 `assumptions_shown` / `caveats`。
3. **先预测，再演示（主动认知原则）**
   - 遵循教育认知研究（Tversky 2002；Hundhausen 2002）：仅在“变化或变换过程本身是学习目标”时使用动画，静态结构关系用静态图或逐步高亮；Scene IR 一等支持 `predict` 字段，引导用户在播放或拖动滑块前先做直觉预测。
4. **零任意代码注入（Schema-Constrained IR）**
   - 前端渲染器绝不 `eval` Agent 生成的 JS 或 Python；所有可视化动作必须通过 Rust 侧 JSON Schema 校验、引用闭合检查与版面 lint 后才下发前端。

---

## 4. 总体架构与数据流

```mermaid
flowchart LR
    A["Agent (探索 / 审债 / 跨域折射)"] -->|"1. sage.probe\n符号验算 / 反例搜索 / 合成实验"| SAGE["mathscape-tool-sage\n(常驻 Resident Worker)"]
    SAGE -->|"不可变 SageProbeReceipt\n(exact LaTeX + 数值帧 + pass/fail)"| A
    A -->|"2. scene.propose\n受约束 Scene IR JSON"| SCENE["mathscape-scene (Rust)\nSchema 校验 / 引用闭合 / 版面 lint / resvg"]
    SCENE -->|"diagnostics 或已哈希 Scene Artifact"| POOL["ArtifactPool + Evidence\n(kind = illustration / numeric_check)"]
    POOL --> FE["Mathscape Frontend (TS/WebView)\nMath Scene Player"]
    FE --> M1["T2b: KaTeX 矩阵分步高亮\n(Manim 风格行×列 / 外积动画)"]
    FE --> M2["T2a: Three.js 轻 3D 子空间\n(向量 / 超平面 / 滑块实时投影)"]
    FE --> M3["T1/T10: 2D 参数板与等高线\n(SVG / JSXGraph / 归因柱图)"]
    FE --> M4["T7/T9: 证明影片与手稿叠加\n(复用 Reader / Cytoscape / Ink)"]
    POOL -.->|"可选归档导出 (v2)"| TYP["Rust Typst Crate\n出版级讲义 / 验算报告 PDF/SVG"]
```

---

## 5. 模块一：`mathscape-tool-sage`（常驻计算探针契约）

完全对齐 [Lean 工具契约 v0](../lean-tool-contract.md) 的受管 Profile 纪律，新增独立 crate `crates/mathscape-tool-sage` 及 MCP 工具 `crates/mathscape-mcp/src/tools/sage.rs`。

### 5.1 受管 Profile 发现与降级策略

按以下优先级只读探测本地计算环境并计算确定性 `profile_fingerprint`：
1. 环境变量 `MATHSCAPE_SAGE_BINARY` 或工作区受管配置 `.mathscape/sage/profiles/profile.json`；
2. macOS 标准应用路径 `/Applications/SageMath-*.app/Contents/Frameworks/Sage.framework/Versions/Current/venv/bin/sage`（如本机已验证的 `SageMath-10-10.app`）；
3. `PATH` 中的 `sage` 可执行文件；
4. **轻量降级后端（Fallback）**：若用户未安装数 GB 的 SageMath，允许降级至受管轻量 Python（`sympy + numpy`）Profile，在回执中显式标注 `backend_kind: "sympy_fallback"`，不静默伪装为完整 SageMath。

### 5.2 常驻 Worker 生命周期（复用 `mathscape-resident`）

实测单次 `sage -c` 冷启动耗时约 `10` 秒，因此必须依托 `mathscape-resident`（`supervisor.rs`）维护单个长寿命受控子进程：
- **通信协议**：stdin/stdout 行分隔 JSON-RPC（单请求严格隔离局部命名空间 `exec(code, fresh_sandbox_globals)`，防止前后请求变量串味）；
- **性能目标**：冷启预热一次后，单次符号化简、核空间计算或小型矩阵实验延迟降至 **`10ms–100ms`**；
- **安全与资源边界**：
  - 禁用网络访问与任意文件系统写入（仅允许读写专属 profile scratch 目录，支持只读加载工作区已登记的 `.npy` / JSON 证据）；
  - 单次探针硬超时（默认 `15s`，上限 `60s`）与内存配额保护；超时或异常崩溃由 `supervisor` 强杀并自动重建干净 Worker，绝不拖垮 Desktop 主进程；
  - 针对 SageMath 预处理器常见陷阱（如字面整数转为 `Integer` 导致 Python `random.Random` 报 `TypeError`），Worker 在内置 prelude 中提供安全辅助工具（如 `safe_rng(seed)`、`to_latex_matrix(M)`、`emit_result(payload)`）。

### 5.3 MCP 工具：`sage.probe` 契约草案

输入参数（只读，不修改地图状态）：
```json
{
  "profile_id": "sage-10.10-local",
  "purpose": "verify_identity | find_counterexample | check_cross_domain_bridge | compute_scene_data",
  "target_refs": ["mathscape:semantic/...", "mathscape:pb_bridge/..."],
  "code": "alpha = var('alpha')\nv = matrix(QQ, 3, 1, [1/3, 2/3, 2/3])\n...",
  "timeout_ms": 15000,
  "expect_mode": "symbolic_exact | numerical_sample"
}
```

输出回执（`SageProbeReceipt v0`，不可变落盘至 profile-local receipt store，大结果走 `artifact.stage`）：
```json
{
  "schema_version": "sage_probe_receipt v0",
  "receipt_id": "mathscape:sage-receipt/...",
  "profile": { "id": "sage-10.10-local", "backend_kind": "sagemath", "fingerprint": "sha256:..." },
  "status": "ok | assertion_failed | runtime_error | timeout",
  "epistemic_grade": "symbolic_exact | numerical_sample",
  "assertions": [
    { "name": "orthogonality_zero_damage", "passed": true, "latex": "u^\\top (W' - W) = 0" }
  ],
  "structured_outputs": {
    "latex_blocks": { "P_alpha": "\\left(\\begin{array}{rrr}...\\end{array}\\right)" },
    "numeric_tables": {},
    "scene_payload": {}
  },
  "stdout_excerpt": "...",
  "elapsed_ms": 42
}
```

### 5.4 `sage.probe` 的三类核心业务消费者

1. **手稿审债反例搜寻（配合 RDTX `I6`）**：当用户手稿出现隐含定义域漏洞（例如范德蒙恒等式未写 $k \le n$ 延拓约定），Agent 调用 `sage.probe` 构造精确反例见证（$n=1, m=2, r=2 \implies C_1^2$ 阶乘越界），作为可复现证据呈现；
2. **跨域关联合理性快检（配合 `EMIR-PB` 与跨学科虫洞游走）**：当 Agent 从高代正交投影跳到凸优化曲率斜投影 $P_M = I - \frac{M^{-1}vv^\top}{v^\top M^{-1}v}$ 时，先静默跑符号探针验证 $P_M^2 = P_M$、$v^\top P_M = 0$ 及非正交样本下的损失降幅，通过后才展示，杜绝伪数学幻觉；
3. **Scene IR 真值数据生成器**：为交互动画产出精确的符号 LaTeX 矩阵、正交补基向量、等高线网格或归因柱状图数据。

---

## 6. 模块二：`mathscape-scene` 与前端原生渲染栈（算绘分离呈现层）

采纳调研报告 §3.3 的 **Scene IR** 主干，并结合近期高维线代与矩阵运算实战需求补充 **矩阵分步原语（T2b）** 与 **极简 Three.js 3D 原语（T2a）**。

### 6.1 渲染与排版生态分工

| 场景类别 | 选用技术栈 | 许可与体积 | 分工理由 |
| --- | --- | --- | --- |
| **动态公式与矩阵分步动画（T2b）** | 前端已有 `katex` + SVG/CSS FLIP 动画 | MIT / 零新增依赖 | 毫秒级 DOM 渲染，支持按行/列/元素高亮与外积展开平滑过渡，直接消费 SageMath `latex()` 产物 |
| **证明即影片 & 手稿叠加（T7 / T9）** | 复用 Reader DOM + `cytoscape` + `perfect-freehand` + SVG 覆盖层 | 已有依赖 | 原生绑定 `data-locator` 与笔迹坐标，零学习成本 |
| **2D 函数板 / 等高线 / 归因图（T1 / T10）** | 原生 SVG + WAAPI（按需引入 `d3-scale` / `JSXGraph`） | ISC / MIT | 拖拽滑块 60fps 零卡顿，精确响应 `what-if` 假设探索 |
| **轻 3D 向量与超平面空间（T2a）** | `three`（仅封装受控子集：向量箭头 + 半透明超平面 + 网格 + 轨道相机） | MIT / 轻量按需打包 | 解决高代子空间投影、反射、SVD 主轴在 2D 无法表达的刚需，避免为全功能 3D 买单 |
| **关键帧静态快照与版面自检** | Rust `resvg` crate | Apache-2.0 | 后端离线将 SVG 关键帧光栅化为 PNG，存为 `Evidence(illustration)` 并供 VLM 检查文字重叠 |
| **出版级讲义与报告导出（v2）** | Rust `typst` crate（可选 `CeTZ`） | Apache-2.0 | 零外部 TeXLive 依赖，将「原文 + 手稿 + RDTX 路线 + SageMath 回执」编排导出为高颜值 PDF/SVG |

### 6.2 扩展版 Scene IR v0.1 核心结构（新增矩阵步进与轻 3D）

在调研报告 §3.3.3 的基础字段（`ir_version`、`illustrates`、`epistemic_status`、`assumptions_shown`、`caveats`、`steps[].predict`）上，扩展两类高频场景 `kind`：

1. **`matrix_stepper`（Manim 风格矩阵分解与乘法步进器）**
   - `matrices`：具名矩阵（数值表 + SageMath 产出的精确分数/符号 LaTeX 单元格）；
   - `steps`：每步声明高亮的行/列索引（如先亮 $v^\top$ 与 $W$ 第 $j$ 列 $\to$ 弹出内积标量 $c_j$ $\to$ 展开秩一外积列 $c_j v$ $\to$ 过渡为 $w_j - \alpha c_j v$），支持步进播放、回退与点击单元格反查推导依据。
2. **`vector_space_3d`（Three.js 极简子空间与投影交互器）**
   - `basis` / `planes`（法向量定义的安全超平面 $v^\perp$）/ `vectors`（静态向量与参数化公式驱动向量，如 `w0 - alpha * dot(v, w0) * v`）；
   - `params`：声明滑块范围、步长与默认刻度（如 `alpha ∈ [0, 6]`，标记关键停靠点 `1: 正交投影`、`2: 镜面反射`、`6: 强负反馈制动`）；
   - `sage_receipt_ref`：可选绑定生成该场景数据的 `SageProbeReceipt` ID，确保前端画出的每一根向量都有可追溯的精确计算来源。

### 6.3 Rust `mathscape-scene` 校验与 MCP 契约

- 新建纯领域层 crate `crates/mathscape-scene`（不依赖 UI 与 SQLite）：
  1. **Schema 与认识论硬校验**：拦截非法 `epistemic_status`、缺失 `caveats` 或超限对象数；
  2. **双档求值路由**：简单 1D/2D 标量表达式由 Rust 白名单求值器直接采样；复杂符号/矩阵场景校验所引用的 `sage_receipt_ref` 一致性；
  3. **确定性版面 lint**：检查 2D 标签包围盒重叠与视口越界，返回结构化 diagnostics 供 Agent 一次性修正；
  4. **哈希与持久化**：通过 orchestrator 写入 Artifact Pool，生成 `Evidence(kind = illustration | numeric_check)`。
- 新增 MCP 工具：`scene.propose`（返回 `scene_id` 与 lint diagnostics）与 `scene.get`。

---

## 7. 分阶段交付切片与黄金验收用例

### Slice 1：后端大脑先落地（`mathscape-tool-sage` + `sage.probe`）
- **交付范围**：受管 Sage Profile 自动探测（支持 `SageMath-10-10.app` 与 `sympy` 降级）+ `mathscape-resident` 常驻 Worker + MCP `sage.probe` + 对话流内置 KaTeX 探针结果卡片（展示断言通过态、精确 LaTeX 矩阵与耗时，取代原始 `print()` 文本）。
- **黄金验收用例 1（手稿审债反例）**：针对《母函数》范德蒙恒等式手稿，$n=1, m=2, r=2$ 触发 `sage.probe` 自动验出狭义阶乘定义越界并生成不可变回执。
- **黄金验收用例 2（跨域关联探针）**：针对 *Weight-Space Programming* 的广义投影算子 $P_\alpha = I - \alpha vv^\top$ 与曲率斜投影 $P_M$，`sage.probe` 在 `100ms` 内完成正交补零干扰符号证明与 $P_M^2 = P_M$ 校验。

### Slice 2：核心高价值 Math Scene（`mathscape-scene` + T7/T9 + 矩阵步进 + 轻 3D）
- **交付范围**：`crates/mathscape-scene` 校验/lint + 前端 `matrix_stepper`（KaTeX 分步高亮）与 `vector_space_3d`（Three.js 受控子集）+ `T7` 证明高亮联动；同步落地「先预测，再播放」交互控件。
- **黄金验收用例 3（实验 1 交互重制）**：将本地已验证的 SageMath 实验 1（`exp1_rank1_projection_operator`）无缝迁移至 Mathscape 原生界面——左侧步进演示 $v^\top W \to v(v^\top W) \to W'(\alpha)$ 的 KaTeX 矩阵列高亮，右侧 Three.js 实时拖动 $\alpha \in [0, 6]$ 滑块看 $w_0$ 穿过安全平面 $v^\perp$，零终端 ASCII 文本。

### Slice 3：2D 统计实验与 Typst 出版级导出
- **交付范围**：`T1/T10` 交互参数板（等高线优化切点与归因对比柱图，承接实验 2 与实验 4 的欧氏 vs Bregman 斜投影可视化）+ Rust `typst` 讲义导出器。

---

## 8. 待用户拍板决策项

| 编号 | 决策项 | 推荐默认值 |
| --- | --- | --- |
| **SP-D1** | 未安装 SageMath 的用户是否启用内置 `sympy + numpy` 降级探针？ | **启用降级**，但在回执与 UI 中显式标明 `sympy_fallback`，避免无 SageMath 时完全瘫痪 |
| **SP-D2** | Slice 2 的前端动画原语顺序：先做「T2b 矩阵步进 + T2a 轻 3D」还是先做「T7 证明影片 + T1 参数板」？ | 视近期主攻主题二选一：若继续攻克高代/ML 论文，**先做矩阵步进 + 轻 3D**；若回归纯数分教材，先做 T7 + T1 |
| **SP-D3** | `sage.probe` 是否允许 Agent 在普通对话里静默自检（不占用主正文版面，仅在折叠探针徽章中展示回执）？ | **推荐默认折叠徽章展示**，用户点击可展开源码、LaTeX 结果与验证回执 ID，兼顾透明与界面清爽 |
| **SP-D4** | 出版级 Typst 导出是否纳入同一工作线，还是作为独立的阅读笔记导出提案？ | 建议**留在 Slice 3**，前期专注打通 `sage.probe` 与交互式 Scene Player 闭环 |
