# 声明式交互数学场景指南（`scene.propose` + `scene.get`）

本指南规范 Agent 在 Mathscape 中用 `MathSceneIr v0` 驱动小π交互场景（支持 `matrix_stepper` 矩阵步进器、`vector_space_3d` 轻 3D 子空间投影器，以及左右联动的 `composite` 双栏场景），严守「算绘分离」「先预测再演示」与认识论红线。

## 1. 什么时候生成交互场景

- **仅当「变换或分解过程本身是学习目标」时使用**（例如矩阵乘法逐列叠加、秩一外积更新 $W'(\alpha) = W - \alpha v(v^\top W)$、高斯消元、分块矩阵运算）；静态结论直接用文字和 KaTeX 公式即可，不要为了炫技堆动画。
- **先算准，再演活**：凡涉及具体数值或符号矩阵元素，优先先调 `sage.probe(purpose="compute_scene_data")` 算出精确 LaTeX 并拿到 `receipt_id`，再把 `receipt_id` 填进 `scene.sage_receipt_ref`——Rust 校验器会核验该回执存在且 `status == "ok"`，前端会展示「源自 SageMath 精确符号回执」溯源标签。

## 2. `matrix_stepper` 最小结构

```json
{
  "ir_version": "math_scene_ir v0",
  "kind": "matrix_stepper",
  "title": "秩一投影 W'(α) = W - α v (v^T W) 逐列拆解",
  "epistemic_status": "numeric_check",
  "assumptions_shown": ["v^T v = 1", "u ⊥ v"],
  "caveats": ["本场景为 3×2 有理矩阵实例示意，非一般维数形式化证明。"],
  "sage_receipt_ref": "mathscape:sage-receipt/<64-hex>",
  "matrices": [
    {
      "id": "vT",
      "label": "v^\\top",
      "role": "input",
      "rows": [[{ "latex": "\\frac{1}{3}" }, { "latex": "\\frac{2}{3}" }, { "latex": "\\frac{2}{3}" }]]
    },
    {
      "id": "W",
      "label": "W",
      "role": "input",
      "col_labels": ["w_1", "u"],
      "rows": [
        [{ "latex": "1" }, { "latex": "2" }],
        [{ "latex": "1" }, { "latex": "-1" }],
        [{ "latex": "0" }, { "latex": "0" }]
      ]
    }
  ],
  "steps": [
    {
      "id": "s1",
      "title": "检验正交列 u 的内积",
      "caption": "行向量 v^T 与第 2 列 u 内积为 0，任意 α 均不扰动该列。",
      "predict": {
        "prompt": "若 u ⊥ v，把 α 调到 6 时第 2 列会变化吗？",
        "choices": ["恒不变（零干扰）", "随 α 线性放大"],
        "reveal_note": "内积 c_2 = v^T u = 0 直接锁死了外积项 α c_2 v = 0。"
      },
      "visible_matrices": ["vT", "W"],
      "operators": ["\\cdot"],
      "highlights": [
        { "matrix_id": "vT", "target": { "scope": "row", "index": 0 }, "tone": "primary" },
        { "matrix_id": "W", "target": { "scope": "col", "index": 1 }, "tone": "secondary" }
      ],
      "formula_latex": "c_2 = v^\\top u = 0"
    }
  ]
}
```

## 3. `vector_space_3d`（轻 3D 子空间、超平面与滑块）与 `composite`（双栏联动）

- **何时选用 `vector_space_3d`**：当正交投影、镜面反射、安全超平面 $v^\perp$、SVD 主轴或参数轨线在 2D 无法清晰呈现时使用；
- **零 `eval` 仿射参数化**：动态向量通过精确基点 + 线性增量声明：`w'(α) = base + Σ param_value * delta`（例如 $w'(\alpha) = w_0 - \alpha (v^\top w_0) v$ 只需把 `base` 设为 `w_0`、`terms` 设为 `[{"param_id": "alpha", "delta": -(v^T w_0) v}]`），浏览器端 60fps 零延迟插值；
- **关键停靠点与轨线**：在 `params[].stops` 标注关键语义刻度（如 `1: 正交投影`、`2: 镜面反射`、`6: 强负反馈制动`），对主运动向量开启 `"show_trail": true` 显示穿过超平面的 1D 轨线，并用 `readouts` 实时显示 $v^\top w'(\alpha)$ 等标量读数；
- **`composite` 双栏实验台**：需要「左边拆解矩阵代数 + 右边拖动 3D 几何滑块」（例如 *Weight-Space Programming* 实验 1）时，设 `"kind": "composite"`, `"layout": "split_horizontal"`, `"panels": [{ "id": "algebra", "title": "...", "kind": "matrix_stepper", ... }, { "id": "geometry", "title": "...", "kind": "vector_space_3d", ... }]`（严格 2 个面板，禁止嵌套 `composite`）。

## 4. 设计与认识论铁律

1. **认识论红线**：`epistemic_status` 只能是 `illustration`、`numeric_check` 或 `sourced_figure`；`caveats` **必填且非空**。任何声称 `proof`/`verified` 的提案会被 Rust 校验器直接拒绝（`epistemic_proof_claim_rejected`）。
2. **先预测，再演示**：在最关键的转折步骤（如零干扰、奇异退化、秩坍缩）尽量提供 `predict`（1 句直觉问题 + 2–3 个简洁选项 + `reveal_note`），引导用户先猜再看揭示。`predict.prompt`、`predict.reveal_note`、`caption` 和单元格 `note` 中的数学记号请用 `$...$` 包裹（例如 `$E_{32}$`、`$-\\frac{3}{4}$`），前端会自动用 KaTeX 渲染。
3. **矩阵顺序与算子连接符**：`visible_matrices` 按**从左到右**的实际运算顺序排列（例如左乘 $E_{32} A^{(2)} = U$ 必须写 `["E32", "A2", "U"]`），并配合可选的 `operators`（如 `["\\cdot", "="]` 或 `["\\times", "="]`）在相邻矩阵间渲染算子符号；高亮时按「左因子用 `primary` → 右操作数用 `secondary` → 结果用 `result`」配色，界面会自动给出从左到右的阶梯脉冲节奏。
4. **单元格反查依据**：为关键结果单元格写简短的 `note`（例如 `"$v^\\top u = \\frac{2}{3} - \\frac{2}{3} + 0 = 0$"`），用户在小π界面点击该单元格即可查看推导依据。
5. **控制认知负荷**：矩阵维数不超过 `8×8`（推荐 `2×2` 到 `4×4`），每步高亮不超过 `6` 处；善用 `visible_matrices` 逐步揭示中间矩阵与结果矩阵。
6. **一次修正**：若 `scene.propose` 返回 `status: "rejected"`，直接按 `diagnostics` 中的 `code` 和 `path` 修正后重提一次即可，不要把未通过的场景说成已生成。
