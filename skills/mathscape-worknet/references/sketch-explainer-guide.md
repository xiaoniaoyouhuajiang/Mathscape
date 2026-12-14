# 受控沙箱交互图解指南（`sketch.propose` + `sketch.get`）

本指南规范 Agent 在 Mathscape 中用 `sketch.propose` 生成**开放域工程结构、数据流与多表征空间同构**的可交互动画图解，与 `sage.probe`、`scene.propose` 形成互补三层分工：

- **算准层 `sage.probe`**：精确符号/数值验算、微型 toy model 数值对照、反例见证；
- **工程直觉桥接层 `sketch.propose`（本指南）**：开放域架构块图、双路对照数据流、二分图 ↔ 矩阵列 ↔ 残差流联动高亮、代码 ↔ 结构 ↔ 算式三联动画等**不适合固定数学原语**的交互示意；
- **数学核心演示层 `scene.propose`**：高精度声明式矩阵步进（`matrix_stepper`）、轻 3D 子空间投影（`vector_space_3d`）及双栏实验台（`composite`）。

## 1. 何时使用与克制边界

- **推荐使用**：当用户卡在“工程结构 / 数据流 / 代码与计算式对应 / 多表征空间同构”（例如全连接二分图的一束边 ↔ 权重矩阵第 $j$ 列 $w_j$ ↔ 激活标量 $a_j$ 写入残差流 $h$；$F_n / F_u$ 双前向差异发现链路；注意力或门控张量 shape 流动）且纯文字拉扯超过 1 轮时，用一张可播放、可点击探索的图解帮用户 1 分钟跨过翻译层。
- **严禁越界抢戏**：一旦已经进入核心矩阵乘法拆解、高斯消元、秩一外积更新或 3D 子空间投影滑块演示，应交棒给 `scene.propose`（享有精确符号绑定、先预测再展开与「问小π这一步」侧问），不要拿 `sketch.propose` 硬写 3D 或矩阵步进器。
- **锚定到聚焦问题**：本轮 `<mathscape_turn_context>` 带 `[mathscape.inquiry_focus]` 时，将 `inquiry_id` 填进 `sketch.propose`，这样图解会持久挂在该问题的资料档案中，哪怕问题结案后也能随时展开回放。

## 2. 过程动画与「图 ↔ 代码 ↔ 算式」三方联动范式

**不要只交一张“已经算完的静态结果看板”**。只要用户请求**动画演示、过程演化、前向/反向传播链路或差异发现流程**，按以下三条标准构造：

1. **必须带可播放分步时间轴（4–6 步）**：
   - 用宿主自带的 `window.ms.stepper({ mount: "#timeline", steps: [...], onStep(i) { ... } })` 挂出统一的「▶ 播放 / ❚❚ 暂停」「‹ / ›」步进、进度点与当前步字幕；
   - 按真实因果顺序分步展开（例如：`1. 配对样本前向` → `2. 残差差归一化得方向 u` → `3. 信号沿二分图流过各列 w_j` → `4. 叠加激活差 Δa_j 计算写入分数 s_j` → `5. 锁定峰值神经元`）；
   - 动效上直接给当前活跃的 SVG 信号边加 `.ms-flow`（虚线流动动画）、给目标节点加 `.ms-pulse`（脉冲高亮）、给数值分数条用 `.ms-bar` + `.ms-bar-fill`（自带 320 ms 宽度缓动增长）。
2. **「神经网络图 ↔ 代码 ↔ 算式」三方同步高亮**：
   - 当用户明确问网络结构、代码和计算式之间的关系时，用 `.ms-code` + `.ms-code-line` 放入 **5–8 行带张量 shape 注释的核心 PyTorch/NumPy 代码**；
   - 在 `onStep(i)` 或点击某个神经元时，同步切换对应代码行的 `.is-active`、SVG 中高亮的信号边/列向量，以及对应的 KaTeX 公式与数值读数。
3. **响应式布局与初始状态一致性（避坑清单）**：
   - 使用 `.ms-grid-2` / `.ms-grid-3` 或 `repeat(auto-fit, minmax(220px, 1fr))`，**禁止写死三栏固定像素宽度**（如 `grid-template-columns: 220px 1fr 250px`），确保在窄对话侧栏和宽屏「小π实验台」都能完整展示不裁切；
   - 水平进度/分数条务必用 `.ms-bar-row` > `.ms-bar` > `.ms-bar-fill`（已内置 `flex: 1; min-width: 56px`），避免裸写 flex 柱条坍缩为 0 px；
   - 所有切换按钮的 `.is-active` 初始态必须由渲染函数统一驱动，不要在 HTML 和 JS 默认变量之间写冲突。

## 3. 调用参数结构

```json
{
  "title": "Astra 定位循环：从配对残差到关键神经元列",
  "summary": "点击「▶ 播放」或逐步行进，同步观察配对样本前向、代码执行行、二分图信号流动与写入分数排序。",
  "html": "<div id=\"timeline\"></div><div class=\"ms-grid-2\">...</div><script>...</script>",
  "caveats": ["本图解为 2 维残差、4 神经元的微型结构示意，仅建立定位与空间同构直觉，非形式证明。"],
  "illustrates": ["mathscape:semantic/mlp-down-proj"],
  "inquiry_id": "mathscape:inquiry/...",
  "sage_receipt_ref": "mathscape:sage-receipt/<可选 64-hex>",
  "libs": ["katex"]
}
```

- `epistemic_status` 固定唯一值 `illustration`（可省略；填 `numeric_check` / `proof` / `verified` 会被直接拒绝）。
- `caveats` **必填且非空**，卡片顶部与底部会常驻认识论免责标签。
- `libs` 默认 `["katex"]`（离线本地 MathML 桥接，零外网依赖）；纯图形不需要公式时可传 `[]`。

## 4. 内置 Mathscape Sketch Kit 速查（零样板、配色原生统一）

宿主会自动为沙箱注入当前主题（曜石黑 / 暖宣纸 / 青岩静夜，切换时实时同步）、自动撑高（`ResizeObserver`）和离线 KaTeX 桥接。**不要手写 `<!DOCTYPE html>`、全局字体 reset、`ResizeObserver` 或 `parent.postMessage`**，直接写内容片段 + 少量局部 `<style>` 和 `<script>` 即可：

- **主题 CSS 变量**：`--ms-panel`、`--ms-panel-raised`、`--ms-panel-deep`、`--ms-control`、`--ms-border`、`--ms-text`、`--ms-text-secondary`、`--ms-text-muted`、`--ms-accent`、`--ms-star-gold`、`--ms-success`、`--ms-warning`、`--ms-error`、`--ms-accent-bg`、`--ms-current-bg`。
- **布局与控件类**：
  - `.ms-grid-2` / `.ms-grid-3`：自适应多栏图解网格；
  - `.ms-card` / `.ms-card-title`：统一圆角细边框分栏容器；
  - `.ms-controls` / `.ms-control` / `.ms-slider` / `.ms-btn` / `.ms-btn.is-active`：控件栏、滑块与按钮；
  - `.ms-pill` / `.ms-readout` / `.ms-legend` / `.ms-note`：标签、等宽数值读数、图例和底部简注。
- **动画、柱条与代码联动类**：
  - `.ms-flow` / `.ms-flow-slow`：加在 SVG `<line>` / `<path>` 上立刻产生沿线流动的信号虚线动画；
  - `.ms-pulse`：加在 SVG 关键节点或高亮元素上产生暖金呼吸脉冲（自动尊重系统减少动效设置）；
  - `.ms-bar-row` / `.ms-bar` / `.ms-bar-fill`（可选 `.is-gold` / `.is-good` / `.is-warn` / `.is-bad`）：不坍缩且自带 320 ms 宽幅过渡的水平分数条；
  - `.ms-code` / `.ms-code-line` / `.ms-code-line.is-active`：等宽代码面板与当前步骤暖金高亮行。
- **内置可播放时间轴助手 `window.ms.stepper(options)`**：
  ```js
  const st = window.ms.stepper({
    mount: "#timeline",
    intervalMs: 1800,
    steps: [
      { title: "1. 配对残差", caption: "循环样本减正常样本得到 Δh" },
      { title: "2. 归一化方向 u", caption: "对多对差值平均并单位化" },
      { title: "3. 列投影 u·w_j", caption: "二分图第 j 束出边即 W_down 第 j 列" },
      { title: "4. 写入打分 s_j", caption: "乘以激活差 Δa_j 筛出关键神经元" }
    ],
    onStep(idx) { render(idx); }
  });
  ```
- **离线数学公式（无需手搓 `<sub>/<sup>`）**：
  - 静态公式：在任意元素上写 `data-tex="s_j = \Delta a_j (u \cdot w_j)"`（行内）或 `data-tex-block="W = W_0 - 6 u (m_{64} \odot u^\top W_0)"`（块级），宿主会在挂载瞬间自动渲染为矢量 MathML；
  - 动态公式（切步或拖动滑块时刷新）：调用 `window.ms.tex(el, "a_j = " + v.toFixed(2))`（第三个参数传 `true` 表示块级）。

## 5. 安全与体量红线（Rust 侧静态拦截）

1. **体量上限 `48 KiB`**（带时间轴与代码联动的完整动画图解推荐控制在 **`6–20 KiB`** 内，既足够精致又生成迅速）。
2. **严格断网**：禁止 `<script src=...>`、`<link>`、`<iframe>`、`<object>`、`<embed>`、`@import`、任何 `http(s)://` / `ws(s)://` 外链（标准 SVG `xmlns="http://www.w3.org/2000/svg"` 除外），禁止 `fetch`、`XMLHttpRequest`、`WebSocket`、`EventSource`。
3. **严格隔离宿主**：禁止访问 `window.parent`、`window.top`、`parent.postMessage`、`__TAURI__`、`localStorage`、`sessionStorage`、`document.cookie`。
4. **一次修正**：若 `sketch.propose` 返回 `status: "rejected"`，直接按带行号的 `diagnostics` 修正后重提一次即可，不要把被拒的图解说成已展示。
