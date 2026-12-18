# SageMath / SymPy 计算探针指南（`sage.docs` + `sage.probe`）

本指南规范 Agent 在 Mathscape 中使用常驻计算探针的语法契约、先查后写流程与认识论纪律。

## 1. 什么时候用 `sage.probe`

如果这次实验是请读者自己作出判断，先按 [例题与实验](problem-design-guide.md) 检查展示时机。计算回执会落盘，卡片即使折叠也可能显示“反例搜寻”等用途。不要提前暴露留给读者的决定。用户明确要你直接计算时按要求执行。

- **手稿审债反例（`find_counterexample`）**：检查手稿中的边界漏洞、隐含条件或特例（例如范德蒙恒等式在 $n=1, m=2, r=2$ 下的狭义阶乘越界），产出可复现反例见证。
- **恒等式与代数推导验算（`verify_identity`）**：验证多项式展开、矩阵乘法、特征值、核空间、正交补、符号微积分与拉格朗日求解。
- **跨域关联合理性快检（`check_cross_domain_bridge`）**：向用户抛出跨域桥接公式（如从正交投影 $I - vv^\top$ 推到曲率感知斜投影 $P_M$）前，先自检幂等性、零干扰性与退化边界，通过后再展开解释。
- **结构化数据生成（`compute_scene_data`）**：为矩阵、表格或后续交互场景产出精确符号 LaTeX 与数值数据。

## 2. 先查后写：`sage.docs` → `sage.probe`

- 凡是不确定构造器名称、关键字参数（例如 `PolynomialRing`、`Matrix.right_kernel`、`binomial`）或当前环境是完整 `sagemath` 还是轻量 `sympy_fallback` 时，**先调用 `sage.docs`**（传 `symbol` 查精确签名，或 `query` 搜索当前已加载命名空间），**不要凭记忆反复盲试**。
- `sage.docs` 直接自省本机常驻运行时，结果与当前安装版本 100% 一致。
- 检索到不同数学领域的同名函数时，先核对返回的 `module` 路径，**切勿跨领域混用同名符号**。

## 3. 纯 Python 语法铁律（严禁 Sage REPL 预处理器语法）

`sage.probe` 在纯 Python 解释器中执行，**不经过 Sage REPL preparser**：

1. **禁止 `R.<x> = QQ[]` 语法**：改为显式构造：
   - Sage 后端：`R = PolynomialRing(QQ, names=("x",)); x = R.gen()`
   - SymPy 降级后端：`x = symbols("x")`
2. **幂运算一律写 `**`，绝不写 `^`**：纯 Python 中 `^` 是按位异或（`2^3 == 1` 会静默算出错误数字）。静态预检会拦截裸 `^`（仅在确实需要按位异或时加 `# allow-bitwise-xor`）。
3. **精确有理数必须显式构造**：纯 Python 中 `1/3` 是浮点数 `0.3333...`！
   - Sage 后端写 `QQ(1) / QQ(3)`、`Matrix(QQ, ...)`、`identity_matrix(QQ, 3)`；
   - SymPy 降级后端写 `Rational(1, 3)`、`Matrix(...)`、`eye(3)`。
   - 若请求 `expect_mode: "symbolic_exact"` 但结果或变量中混入 `float` / `RDF` / `RealNumber`，系统会自动把 `exactness` 诚实降标为 `numeric_float` 并附告警。
4. **只读沙箱边界**：禁止导入 `os` / `sys` / `subprocess` / `socket` / `urllib` / `http` / `requests` / `pathlib` / `ctypes` 或调用 `open()` / `exec()` / `eval()`。允许标准数学与科学计算库（`sage.*`、`sympy`、`numpy`、`scipy`、`math`、`fractions`、`itertools`、`functools`、`random` 等）。

## 4. 内置 Prelude 辅助函数（让小π渲染 KaTeX 探针卡）

优先使用以下内置函数而非裸 `print()`，小π界面会自动将其渲染为漂亮的 KaTeX 验算卡片：

- `assert_eq(name, lhs, rhs, latex=None)`：精确符号相等断言（支持 Sage/SymPy 矩阵与符号表达式化简判零）；
- `assert_true(name, cond, latex=None)`：布尔条件断言；
- `emit_latex(name, expr)`：自动用 `latex(expr)` 渲染为 KaTeX 展示块（矩阵、分式、符号算子，取代丑陋 ASCII 矩阵）；
- `emit_table(name, data)`：输出结构化 JSON 表（自动转换 Sage `Integer`/`Rational`/`Matrix`）；
- `emit_scene_payload(data)`：输出可供场景组件消费的结构化数据；
- `to_latex(expr)`：把对象转为 LaTeX 字符串；
- `safe_rng(seed)`：返回 `random.Random(int(seed))`（规避 Sage `Integer` 类型冲突）。

## 5. 认识论与回复翻译纪律

1. **绝不信任失败、超时或被预检拒绝的运行**：当 `receipt.status != "ok"`（如 `assertion_failed`、`runtime_error`、`timeout`、`lint_rejected`）时，必须修复重跑或如实向用户说明“验证未通过/发现反例”，绝不从半截错误输出里硬推结论。
2. **绝不把计算探针冒充形式化证明**：`sage.probe` 的回执永远是 `epistemic_grade: "computational_probe"`；回复中必须诚实区分：
   - `exact_symbolic`：精确符号计算验证（仍非 Lean 内核证明）；
   - `numeric_float`：数值抽查（仅作直觉或反例线索，绝非严格证明）；
   - `sympy_fallback`：若运行在 SymPy 降级后端，涉及 Sage 专有代数结构时如实说明当前后端限制。
3. **把代码输出翻译回数学语言**：不要把原始 JSON 或大段 Python 贴给用户看；用用户手稿或教材的记号把结论讲清楚，详细断言、LaTeX 矩阵与回执 ID 已经由小π的 KaTeX 探针卡片折叠呈现。
