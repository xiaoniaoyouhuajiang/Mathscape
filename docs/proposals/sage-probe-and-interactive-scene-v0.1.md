# SageMath 计算探针与声明式交互数学场景提案 v0.1

状态：开发提案草案（Slice 1 `sage.docs` / `sage.probe`、Slice 2a `matrix_stepper`、Slice 2b `vector_space_3d` / `composite` /「问小π这一步」均已合入主干；2026-12-11 修订：基于真实 Astra 博客工作区对话复盘，增补 §9「工程到数学的交互图解桥接」与 Skill/姿态联动修复，规划为阶段 1 补充 PR / 阶段 2 前评估项）。本文面向 Mathscape 的**中间层数学计算验证**与**高审美交互式可视化/动画渲染**提出架构与契约草案；不直接替代 [Lean 工具契约 v0](../lean-tool-contract.md) 或 EMIR/RDTX 核心规范，实施前需结合本文第 8 节待决项冻结版本化接口。

参考基础：[架构](../architecture.md)、[Lean 工具契约 v0](../lean-tool-contract.md)、[Phase 0 契约](../phase0-contract.md)、[核心工作流基础设施扩展草案 v0.1](core-workflow-foundations-extension-v0.1.md)、外部调研《“解释展开”的引导设计 · 内置数学动画引擎》（2026-10-27）、外部调研 `VeryMath/AI4Math-Sagemath-skill`（2026-12-06）以及与本文配对的[手稿驱动费曼演绎对齐提案 v0.1](ink-feynman-alignment-and-external-ingest-v0.1.md)。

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
| 外部计算后端 | `mathscape-tool-lean` 已冻结受管 Profile 探测、环境指纹、argv-safe 执行与不可变验收回执；`mathscape-resident` 已具备子进程守护（`supervisor.rs` / `child.rs`） | 尚无 `mathscape-tool-sage`；单次 `sage -python` 冷启动耗时约 `2–10s`，直接按次拉起无法支撑高频探针与交互实验 |
| MCP 校验工具 | `mathscape-mcp/src/tools/` 已有 `lean.rs`、`stage.rs`、`propose.rs`、`ask.rs` | 缺少面向 Agent 的只读运行时 API 检索工具 `sage.docs`、符号/数值探针工具 `sage.probe` 与声明式动画提案工具 `scene.propose` / `scene.get` |
| 场景播放器 | `frontend/src/sandbox/scene/types.ts` 已跑通声明式 `ToolScene` 地图回放；`frontend/package.json` 已有 `katex 0.18`、`cytoscape 3.34`、`perfect-freehand 1.2` | 缺少面向数学对象本身的 **Math Scene IR**（矩阵分步高亮、轻 3D 子空间变换、2D 等高线/参数板、证明影片与手稿叠加同步） |
| 出版级排版 | 阅读器使用 `markdown-it + katex`，擅长实时 DOM 渲染 | 缺少离线出版级长文讲义/探针报告导出能力（`typst` Rust crate 尚未接入） |

---

## 3. 设计原则与认识论红线

1. **算绘彻底解耦（Compute vs. Present）**
   - **SageMath 只管算准**：负责精确符号化简、有理矩阵运算、核空间/正交补/SVD、符号微积分与拉格朗日求解、数值反例搜索，并输出纯结构化 JSON（标准 LaTeX 字符串 + 精确坐标/关键帧数组），绝不输出终端 ASCII 排版或静态粗糙位图作为主展示。
   - **前端只管演活**：前端预置少量高质量通用数学可视化原语组件，按已校验的 Scene IR JSON 做 60fps 交互渲染；连续参数滑块（如拖动 $\alpha \in [0, 6]$ 观察向量穿过超平面）在浏览器端直接基于 SageMath 算好的精确基点做实时插值，零往返延迟。
2. **认识论双轴隔离（严守 EMIR §9.1 / RDTX §2.3 / PB-INV-05）**
   - `sage.probe` 产出的回执永远标记为 `computational_probe`，且强制拆分两项独立标签：**后端身份** `backend_kind: "sagemath" | "sympy_fallback"` 与 **精确性等级** `exactness: "exact_symbolic" | "numeric_float"`（请求 `symbolic_exact` 时若代码中混入浮点或数值类型自动降标并附诊断告警），**严禁**静默降级、把数值抽查说成严格证明，或冒充/提升 `kernel_verified`；
   - 所有 Math Scene 的 `epistemic_status` 严格枚举为 `illustration | numeric_check | sourced_figure`，Rust 校验器硬性拒绝任何声称 `proof` 或 `verified` 的场景提案；UI 播放区常驻「示意 / 计算检验，非形式证明」标签及 `assumptions_shown` / `caveats`。
3. **先预测，再演示（主动认知原则）**
   - 遵循教育认知研究（Tversky 2002；Hundhausen 2002）：仅在“变化或变换过程本身是学习目标”时使用动画，静态结构关系用静态图或逐步高亮；Scene IR 一等支持 `predict` 字段，引导用户在播放或拖动滑块前先做直觉预测。
4. **零任意代码注入（Schema-Constrained IR）**
   - 前端渲染器绝不 `eval` Agent 生成的 JS 或 Python；所有可视化动作必须通过 Rust 侧 JSON Schema 校验、引用闭合检查与版面 lint 后才下发前端。

---

## 4. 总体架构与数据流

```mermaid
flowchart LR
    A["Agent (探索 / 审债 / 跨域折射)"] -->|"0. sage.docs\n运行时查签名与文档"| SAGE["mathscape-tool-sage\n(常驻 Resident Worker)"]
    A -->|"1. sage.probe\n纯 Python 符号验算 / 反例搜索"| SAGE
    SAGE -->|"不可变 SageProbeReceipt\n(exact LaTeX + 精确性标签 + pass/fail)"| A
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

### 5.1 受管 Profile 发现、真计算冒烟自检与降级策略

按以下优先级只读探测本地计算环境、执行**真实计算冒烟检查**（而非仅检查二进制存在），并计算确定性 `profile_fingerprint`：
1. 环境变量 `MATHSCAPE_SAGE_BINARY`（`sage` 入口，自动以 `-python` 启动）/ `MATHSCAPE_SAGE_PYTHON`（直接指向带 Sage 或 SymPy 的 Python 可执行文件）或工作区受管配置 `.mathscape/sage/profiles/profile.json`；
2. macOS 标准应用路径 `/Applications/SageMath-*.app/Contents/Frameworks/Sage.framework/Versions/Current/local/bin/sage`（须经 `sage -python` 启动以自动挂载 `local/bin` 下的 `gap`/`pari`/`singular` 等子后端；如本机已实测验证的 `SageMath-10-10.app`，冷启动仅约 `2.0s`）；
3. `PATH` 中的 `sage` 可执行文件及常见 conda 环境（`sagemath-env` / `sage_env` / `sage` / `sagemath`）；
4. **轻量降级后端（Fallback）**：若用户未安装数 GB 的 SageMath，允许降级至本机带 `sympy`（可选 `numpy`）的 Python Profile，在回执与 UI 中显式标注 `backend_kind: "sympy_fallback"`，不静默伪装为完整 SageMath。

**真实计算冒烟检查（Smoke Test）**：候选解释器必须通过最小符号冒烟（Sage 后端：`factor(2024)` + `PolynomialRing(QQ, names=('x',))` + `Matrix(ZZ, [[1, 2], [3, 4]]).det() == -2`；SymPy 降级后端：`sympy.factorint(2024)` + `sympy.Matrix([[1, 2], [3, 4]]).det() == -2`）才视为可用 Profile，避免坏环境或缺失 `gap` 动态依赖在调用时才暴露。

### 5.2 纯 Python 语法契约与预检（吸收 `AI4Math-Sagemath-skill` 教训）

`sage.probe` 统一运行在**标准纯 Python 语法**的常驻 Sage/SymPy Worker 中（**不经过** Sage REPL preparser），从根源避免预处理器对字面整数、切片和第三方库造成的隐蔽冲突：
- **显式母环/域构造**：写 `QQ(1) / QQ(3)`、`PolynomialRing(QQ, names=("x",))`、`Matrix(QQ, ...)`、`GF(7)`，**禁止** `R.<x> = QQ[]` 等 preparser 语法；
- **幂运算必须用 `**`**：在纯 Python 中 `^` 是按位异或而非幂运算。Rust 侧在执行前运行轻量静态预检（`lint.rs`）：遇到 `.<...>` 语法直接返回可操作错误诊断；检测到表达式中疑似把 `^` 当作幂运算时给出结构化告警，避免静默算出错误数字；
- **禁止静默隐式浮点**：纯 Python 里的 `1/3` 会产出 `float` 而非有理数 `QQ(1)/QQ(3)`。Worker 执行完成后检查断言与结构化结果中是否混入 `float`/`RDF`/`RealNumber`/`numpy.floating`，在回执中诚实报告 `exactness: "exact_symbolic" | "numeric_float"`。

### 5.3 常驻 Worker 生命周期（复用 `mathscape-resident`）

单次 `sage -python` 冷启动耗时约 `2–10` 秒，因此依托 `mathscape-resident`（`Supervisor` / `ResidentChild`）维护单个长寿命受控子进程（由 MCP 服务进程按需懒启动、并在同一会话的多轮调用间保持热态）：
- **通信协议**：stdin/stdout 行分隔 JSON-RPC，支持 `op: "docs"`（运行时自省查 API）与 `op: "probe"`（在隔离局部命名空间 `exec(code, fresh_sandbox_globals)` 中执行探针，防止前后请求变量串味）；
- **性能目标**：冷启预热一次后，单次符号化简、核空间计算或小型矩阵实验延迟降至 **`10ms–100ms`**；
- **安全与资源边界**：
  - 静态拒绝高危模块导入与网络/系统调用（`subprocess`、`socket`、`urllib`、`http`、`requests`、`ctypes`、`os.system`、`shutil.rmtree` 等），并限制单次代码体积（上限 `64 KiB`）；
  - 单次探针硬超时（默认 `15s`，上限 `60s`）与输出字节上限保护；超时或异常崩溃由 `Supervisor` 整组强杀并自动重建干净 Worker，绝不拖垮 Desktop 主进程；
  - Worker 在内置 prelude 中提供统一辅助函数：`assert_eq(name, lhs, rhs, latex=None)`、`assert_true(name, cond, latex=None)`、`emit_latex(name, expr_or_str)`、`emit_table(name, data)`、`emit_scene_payload(data)`、`to_latex(expr)`、`safe_rng(seed)`（确保 Sage/SymPy 两种后端都能产出一致的结构化回执）。

### 5.4 MCP 工具：`sage.docs` 与 `sage.probe` 契约

与 `mathlib.search` → `lean.check` 的「先查再验」双工具范式严格镜像，提供一对只读 MCP 工具（不修改工作区地图）：

1. **`sage.docs`（运行时 API 与文档检索）**：
   - 输入：`{ "query": "PolynomialRing", "symbol": "PolynomialRing", "limit": 8, "profile_id": "auto" }`（`query` 与 `symbol` 二选一或同时提供）；
   - 实现：直接调用常驻 Worker 对**当前真实加载的 SageMath / SymPy 命名空间**执行 `inspect` / `sageinspect` 运行时自省检索——零静态文件膨胀（不引入数千个静态 `.rst`/`.md` 语料），且与本机 Sage 10.10 或 SymPy 版本 **100% 同步**；
   - 输出：匹配符号的精确签名、模块来源、纯 Python 风格文档摘录，供 Agent 在不熟悉冷门构造器或关键字参数时“先查再写”，避免凭记忆盲猜。

2. **`sage.probe`（纯 Python 符号与数值探针）**：
   - 输入参数（只读，不修改地图状态）：
```json
{
  "profile_id": "auto",
  "purpose": "verify_identity | find_counterexample | check_cross_domain_bridge | compute_scene_data",
  "target_refs": ["mathscape:semantic/...", "mathscape:pb_bridge/..."],
  "code": "alpha = var('alpha')\nv = Matrix(QQ, [[QQ(1)/QQ(3)], [QQ(2)/QQ(3)], [QQ(2)/QQ(3)]])\nassert_eq('unit_norm', (v.T * v)[0, 0], QQ(1))\nemit_latex('P_alpha', identity_matrix(QQ, 3) - alpha * v * v.T)\n",
  "timeout_ms": 15000,
  "expect_mode": "symbolic_exact | numerical_sample"
}
```

   - 输出回执（`SageProbeReceipt v0`，不可变落盘至工作区 `.mathscape/sage/receipts/<sha256>.json`）：
```json
{
  "schema_version": "sage_probe_receipt v0",
  "receipt_id": "mathscape:sage-receipt/...",
  "profile": {
    "id": "sage-10.10-local",
    "backend_kind": "sagemath",
    "version": "SageMath version 10.10",
    "fingerprint": "sha256:..."
  },
  "status": "ok | assertion_failed | runtime_error | timeout | lint_rejected",
  "epistemic_grade": "computational_probe",
  "exactness": "exact_symbolic | numeric_float",
  "assertions": [
    { "name": "orthogonality_zero_damage", "passed": true, "latex": "u^\\top (W' - W) = 0" }
  ],
  "structured_outputs": {
    "latex_blocks": { "P_alpha": "\\left(\\begin{array}{rrr}...\\end{array}\\right)" },
    "numeric_tables": {},
    "scene_payload": {}
  },
  "diagnostics": [],
  "stdout_excerpt": "...",
  "elapsed_ms": 42
}
```

### 5.5 Agent 引导纪律（`references/sage-probe-guide.md`）

在 `skills/mathscape-worknet/references/sage-probe-guide.md` 中固化四条实操纪律：
1. **先查后写**：不确定 Sage/SymPy 构造器或参数名时，先调 `sage.docs` 查运行时签名，再写 `sage.probe`；不靠猜测反复撞错；
2. **绝不信任失败或截断的运行**：`status != "ok"` 时必须排错重跑或如实向用户报告“验证未通过”，绝不从半截报错输出推断结论；
3. **不跨领域混用同名符号**：检索到不同数学领域的同名函数时，核对模块路径后再调用；
4. **把计算输出翻译回数学语言**：回复用户时将 `sage.probe` 的精确结果翻译回用户手稿/教材的记号与数学语言，并用显式语言区分“符号精确验证”“数值抽查”与“形式化证明”（详细回执与 LaTeX 矩阵默认折叠在小π的 KaTeX 探针卡中展示，保持对话清爽）。

### 5.6 `sage.probe` 的三类核心业务消费者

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

### Slice 1：后端大脑先落地（`mathscape-tool-sage` + `sage.docs` + `sage.probe`）
- **交付范围**：受管 Sage Profile 自动探测与真计算冒烟自检（支持 `SageMath-10-10.app`、`PATH`/conda 及 `sympy` 降级）+ 纯 Python 语法预检 + `mathscape-resident` 常驻 Worker + MCP `sage.docs` & `sage.probe` + worknet skill `sage-probe-guide.md` + 小π对话流内置 KaTeX 探针结果卡片（展示断言通过态、精确 LaTeX 矩阵、`backend_kind`/`exactness` 认识论标签与耗时，取代原始 `print()` 文本）。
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
| **SP-D5** | `sketch.propose`（受控沙箱交互图解）是否作为阶段 1 补充 PR 与 Skill/姿态修复一并落地（在阶段 2 细粒度审核之前）？ | **已拍板并实现**（方案 A：原生 HTML/SVG/Canvas + 内置轻量 Sketch Kit + 离线 KaTeX MathML 桥接 + 零网络 CSP + 持久化回放 + 问题档案索引） |
| **SP-D6** | `sketch.propose` 的单文件体量上限与是否内联离线 KaTeX？ | **已拍板并实现**：单文件上限 **`48 KiB`**；宿主自动注入 `--ms-*` 主题与 Sketch Kit 样式、通过受限 `postMessage` 提供离线 KaTeX MathML 渲染桥接（零外网），Schema 预留 `libs` 扩展槽位 |

---

## 9. 2026-12-11 实战修订：从工程迷惑到数学内核的交互图解桥接（阶段 1 补充 / 阶段 2 前评估）

### 9.1 真实案例复盘（Astra *Weight-Space Programming* 工作区对话）

在工作区原生小π实测（`.mathscape/dialogue/` 线程 `d1`，2026-12-11 `14:12–19:14`，共 10 轮对话、6 张 iPad 手写片段，文档 `astra发现问题？`，问题模式 `unblock`）中，通过 `scripts/inspect-sandbox.py -s workspace pi-turns` 复盘暴露出三个具体问题：

1. **多模态读图已经成立，但空间同构靠纯文字拉扯极慢**：小π准确读出了 6 张 213–585 笔手稿中的细微错误（红框 `MLP 16` 误标、下标 `W_{21}` 反转、$\Delta h^{(p)}$ 减法方向相反、颜色区分等），但用户仅为了把「全连接二分图 ↔ 矩阵列向量 $w_j$ ↔ 激活标量 $a_j$ 写入残差流 $h_{16}$」这一层空间同构对齐，就消耗了 **2 小时与 4 轮手写返工**（片段 #1–#4）。全流程 10 轮内 `scene.propose` 与 `sage.probe` 调用次数均为 **0**。
2. **引导规则失配（`unblock` 工程解惑 vs 习题证明防剧透）**：用户在片段 #1 明确写了「残差流如何和 `<网络结构>` 以及 `<具体过程>` 关联，算式和工程的大概代码是什么？」，但 `references/ink-alignment-postures.md` 中的 `stuck_diagnose` 沿用「奥数/证明习题不剧透」纪律，既压掉了带 shape 注释的最小 PyTorch/NumPy 骨架代码，也未提及 `scene.propose` 触发时机，导致用户在工程翻译层停留了 5 小时才刚走到 $s_j = \Delta a_j (u\cdot w_j)$，尚未进入真正的数学核心（$W = W_0 - 6 u(m_{64}\odot u^\top W_0)$ 的秩一编辑与过冲反转机制）。
3. **视觉原语存在“桥前断层”**：现有 `math_scene` 原语（`matrix_stepper`、`vector_space_3d`、`composite`）擅长演示**进入数学 part 之后**的矩阵拆解与 3D 投影，但无法覆盖开放域的**工程-数学翻译层**（如二分图与矩阵列联动高亮、Transformer 残差流块图、双前向对照 $F_n/F_u$ 数据流）。为每个工程领域（Transformer、Diffusion、编译、物理…）在 Rust 中硬编码声明式 IR 会导致原语无限膨胀。

### 9.2 三层计算与视觉分工（互补而非替代）

| 层级 | 工具 | 核心职责 | 典型示例（以 Astra 为例） |
| --- | --- | --- | --- |
| **算准层 / 微型实验室** | `sage.probe` | 精确符号/数值验算、微型 toy model 数值对照、反例见证 | 跑一个 $d=3, n=4$ 的 toy MLP，打出 $F_n/F_u$ 的 $a, h, \Delta h, u, s_j$ 与系数 $\alpha=1$ vs $6$ 的输出差异 |
| **工程直觉桥接层（新增）** | `sketch.propose`（受控沙箱交互图解） | 开放域工程架构、数据流、多表征空间同构（图论 ↔ 矩阵、模块 ↔ 残差流）的轻量可交互示意，帮用户 1 分钟跨过工程翻译进入数学核心 | 左侧神经元圆点（带 $a_j$ 滑块）↔ 悬停同步高亮二分图红线束与矩阵第 $j$ 列 $w_j$ ↔ 右侧残差 $L=\sum a_j w_j$ 与 $u$ 方向投影；$F_n/F_u$ 双路对照流程 |
| **数学核心演示层（已有）** | `scene.propose`（`math_scene`） | 高精度声明式数学变换（绑定 `sage_receipt_ref`、先预测再揭示、轻 3D 子空间、接「问小π这一步」侧问） | $W'(\alpha) = W_0 - \alpha u (m_{64} \odot u^\top W_0)$ 矩阵分步 + 3D 超平面 $u^\perp$ 滑块演示 |

### 9.3 阶段 1 补充 PR 范围（阶段 2 前评估与落地）

#### Part A：Skill 与手稿姿态引导修复（低成本、立刻生效）
1. **区分 `unblock` 工程/概念解惑与数学证明卡壳**（修订 `skills/mathscape-worknet/references/ink-alignment-postures.md` 与 `SKILL.md`）：
   - 当 `[mathscape.inquiry_focus]` 的 `mode == "unblock"` 且用户明确询问工程结构、代码映射或实验流程时，`stuck_diagnose` 允许并鼓励直接给出 **10–20 行带张量 shape 注释的最小等价代码**或用 `sage.probe` 跑一组微型数值对照，把“留白思考”留给真正的数学结构问题，而非拖在工程记号翻译上；
   - 仅在纯数学证明推演或用户主动请求不剧透时严格执行最小提示与结尾小测验。
2. **在手稿对齐规范中显式接通 `scene.propose` / `sage.probe`**：
   - 在 `ink-alignment-postures.md` 增补触发条件：当用户连续卡在矩阵乘/列空间/投影/秩一更新等变换过程时，主动调用 `scene.propose`（必要时先 `sage.probe` 算真值）呈现交互场景；当用户卡在具体数值直觉（如 $\Delta a_j$ 与 $u\cdot w_j$ 的作用分离）时，主动用 `sage.probe` 给一组小维数数值表。

#### Part B：受控沙箱交互图解（`sketch.propose` / `sketch.get`，严格守住安全与认识论红线）
不违反 §1.1「禁止在宿主 WebView 中执行任意未受控 JS」的原则，通过独立沙箱 iframe 隔离承接开放域工程与直觉图解：

1. **安全与隔离红线**：
   - 必须渲染在 `<iframe sandbox="allow-scripts">`（`srcdoc` 模式，**严禁** `allow-same-origin`、`allow-top-navigation`、`allow-popups`、`allow-forms`）；
   - 注入严格 CSP：`default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:;`——彻底阻断外网请求、本地文件读取、Tauri IPC 与宿主 DOM 访问；
   - 宿主仅通过只读内联样式表把当前主题色变量（`--ms-*`，兼容羊皮纸/黑曜石）及按需本地离线 KaTeX 传入 iframe，并通过 `postMessage` 只接受受限的高度自适应消息（`resize`，钳位在 `[180px, 680px]`）。
2. **认识论红线**：
   - `epistemic_status` 固定唯一值 `illustration`（不可声明 `numeric_check` 或 `proof`），`caveats` 必填非空；
   - 卡片顶部常驻「**直觉与工程示意 · 非形式证明**」徽标与折叠 `caveats`；若图解展示真实算术数值，建议在元信息中附带可选 `sage_receipt_ref` 供溯源。
3. **体量、校验与持久化**：
   - MCP 工具 `sketch.propose` 接收 `{ title, summary, html, caveats, illustrates?, inquiry_id?, sage_receipt_ref? }`；Rust 侧执行大小上限校验（建议 ≤ `48 KiB`）、静态禁用外链标签（`<script src=...>`、`<link href="http...">`、`fetch(`、`XMLHttpRequest`、`window.parent` / `__TAURI__`）后，作为不可变对象落盘至 `.mathscape/sketch/<sha256>.json`；
   - 前端在对话流中以可折叠/可全屏展开卡片渲染（与 `scene` 卡视觉语言一致），并可随聚焦问题在「问题资料区 / 对话回放」中持久复看；
   - **触发克制**：仅当空间拓扑、数据流或多表征联动明显超出文字/静态公式表达能力且不适合 `scene.propose` 原语时使用，不抢占数学核心场景的 `scene.propose`。
