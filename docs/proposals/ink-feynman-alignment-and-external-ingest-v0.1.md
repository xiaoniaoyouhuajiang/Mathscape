# 手稿驱动的费曼演绎对齐工作流与外部材料摄取提案 v0.1

状态：开发提案草案，2026-12-04。本文承接 [手稿融入 Mathscape 笔记本提案 v1](ink-notebook-integration-v1.md) 与 [核心工作流基础设施扩展草案 v0.1](core-workflow-foundations-extension-v0.1.md)，把**用户手稿及局部套索笔迹**升级为驱动 Agent 深度理解与认知对齐的一等交互中枢，并补齐**外部网页/博客/Markdown 材料入库**通道；与[SageMath 计算探针与声明式交互数学场景提案 v0.1](sage-probe-and-interactive-scene-v0.1.md) 互为表里。

---

## 1. 目标与背景（来自真实学习验证的核心痛点）

在连续多日的真实数学学习（《母函数》定理自证与课后习题攻坚、前沿技术博客 *Weight-Space Programming* 的跨学科解构）中，我们发现单纯依赖“阅读器 + 文本聊天框”存在四个顽固断层：

1. **「提问悖论」：缺乏上下文时，用户往往提不出精准的问题**
   - 当学习者面对不熟悉的前沿方法（例如 Astra 如何用 `teacher_forced` 抓取激活并做均值差分，再转为秩一修正算子 $W' = W - \alpha v(v^\top W)$）时，大脑中的理解往往是局部正确、局部错位、局部模糊的混合态。用纯文字逐句发问不仅费力，而且常常因为遗漏关键前提导致多轮错位沟通。
   - **破局核心（「手稿 + 费曼演绎」对齐）**：相比憋着想问题，**让用户直接把自己当前的认知结构画在手稿上“演绎”给 Agent 看**具有双重高价值：
     - **对 Agent**：手稿拥有纯文本难以企及的信息带宽——精确数学符号、空间因果箭头、分块括号、以及**颜色语义**（如黑笔推演、红笔标出“似乎”“存疑”或关键假设），能让 Agent 一眼透视用户完整的心智模型及精确分叉点；
     - **对用户**：把模糊印象整理成可向他人讲清楚的手稿演绎，本身就是强思考、强自检（费曼学习法与 ICAP 建构层级），彻底守住 Mathscape **“引导思考而非替代思考”** 的底线。
2. **现有手稿套索与快照流偏向“重型归档”，缺少灵动的局部笔迹投喂通道**
   - 现有流程要求先拍整页只读快照，再在 `InkEvidencePanel` 中圈选并登记为永久 `Ink SourceSpan`。而在真实推演中，一页草稿纸上混杂着大量废算和真正想请教/演绎的一小块核心笔迹——用户需要一个**轻量缓存空间（笔迹套索暂存区）**，能随手圈出 1～3 块局部笔迹（哪怕跨页），零阻力地连同当前行为上下文一并送给 Agent。
3. **Agent 回应形式过于单一，未回到用户的草稿纸上下文**
   - 用户提交手稿演绎或自证后，往往只收到大段纯文字反馈，还要自己在纸上人肉对照“它说的是我写的第几行哪个符号”。最理想的回应应当是**多模态组合**：自然语言精准对账 + **手稿叠加批注层（红笔圈点/留白骨架）** + `SageMath` 探针验算 + `Scene IR` 交互动画。
4. **前沿学习入口被卡死在“本地 PDF”**
   - 现代工程师与研究者的大量困惑源头不是厚重的 PDF 教材，而是**一篇前沿技术博客 URL（如 `rikiyat.github.io/blog/weight-space-programming/`）、arXiv HTML 页面或社区讨论帖**。系统目前缺少将外部网页与零散 Markdown 冻结为不可变受管材料的轻量化入口。

### 1.1 非目标（Non-goals）

- 本提案**不**改变“用户主动触发”原则——探索书写期间 Agent 默认静默，绝不未经点击弹窗打断思考；
- 本提案**不**允许 Agent 直接修改或覆盖用户的 `InkDocument` 原始笔迹流（Agent 批注永远处于独立的只读叠加层）；
- 本提案首版**不**做全网爬虫或自动跟踪网页实时更新——外部网页按抓取时刻冻结为不可变内容快照，确保 `SourceSpan` 回链永不漂移。

---

## 2. 当前事实与缺口对照

| 领域 | 当前代码库事实 | 缺口 |
| --- | --- | --- |
| 笔迹套索 | `frontend/src/ink/lasso.ts` 与 `canvas.ts` 已实现高精度笔画级套索（>50% 采样点命中、实时选区光晕、`selectedStrokeIds` 有序集） | 套索仅服务于只读快照的「登记为来源证据」（`evidence-panel.ts`）或画板变换；缺少**实时可编辑手稿上的局部笔迹缓存区（Clip Tray）**与一键投喂 Agent 交互 |
| 跨端同步 | `apps/mathscape-desktop` + `frontend/src/ink/pad.ts` 已通过局域网 HTTPS/WSS 实现平板笔迹实时镜像与「推送到平板」 | 平板套索无法直接把选中的笔迹片段推送到电脑端 Sandbox 对话框待发区 |
| 手稿上下文与渲染 | `NoteLink`（[手稿融入提案 v1](ink-notebook-integration-v1.md)）已定义手稿与原文的关联；`crates/mathscape-ink-raster` 已支持服务端自由笔迹光栅化 | 缺少将「局部笔迹裁剪图 + 颜色信息 + `NoteLink` 锚点 + 用户行为姿态」自动打包为 `ContextEnvelope` 的直通协议 |
| Agent 回应到画布 | Sandbox 对话仅支持 Markdown 文本与地图 `Cite` 芯片；`mathscape-mcp/src/tools/ink.rs` 仅支持读取手稿图像 | 缺少 Agent 向手稿输出只读**矢量批注叠加层（Overlay）**及**留白演绎骨架（Faded Scaffold）**的契约与渲染层 |
| 外部材料摄取 | `mathscape-artifact` + `mathscape-pdf` + `mathscape-tool-marker` 仅完整打通本地 PDF $\to$ Marker $\to$ Managed Markdown | 缺少粘贴 URL / 拖入外部 Markdown 一键冻结为不可变 `Managed Markdown Artifact` 并接入 Reader、`NoteLink` 与 `EMIR-PB` 现象层的通道 |

---

## 3. 核心交互闭环设计

```mermaid
flowchart TD
    EXT["外部入口：URL 博客 / arXiv HTML / .md\n或本地教材 PDF"] -->|"冻结为不可变 Managed Markdown"| READ["Reader 阅读 & 预置网路线规划\n(EMIR Core + PB + user.ask)"]
    READ -->|"NoteLink 绑定题目/段落"| INK["平板 InkPad / 桌面画板\n用户自由推导或做费曼认知演绎"]
    INK -->|"套索圈选核心笔迹 (支持跨页多块)"| TRAY["InkClipTray (笔迹缓存空间)\n保留矢量笔画 / 颜色 / bbox / 缩略图"]
    TRAY -->|"一键选姿态芯片 + 可选口语说明\n(听我演绎 / 帮审漏洞 / 卡壳诊断 / 试错对比)"| ENV["自动打包 InkAlignmentEnvelope\n笔迹切片 + 整页语境 + NoteLink 锚点 + 行为姿态"]
    ENV --> AG["Mathscape Agent\n读图 + 查 EMIR/PB 网络 + 可选调 sage.probe"]
    AG --> R1["文字精准对账\n(哪几块对 / 哪步偏 / 局部笔误 vs 结构墙)"]
    AG --> R2["AgentInkOverlay (只读红笔批注层)\n或留白演绎骨架 (Faded Scaffold)"]
    AG --> R3["可选联动：Scene IR 交互动画\n或 SageMath 实验卡片"]
    R2 -.->|"叠加回原画板，不改动用户原笔迹"| INK
```

---

## 4. 模块一：笔迹套索缓存空间（`InkClipTray`）与跨端灵动交互

### 4.1 区分「临时演绎切片（`InkClip`）」与「正式来源证据（`Ink SourceSpan`）」

沿用 [手稿融入提案 v1](ink-notebook-integration-v1.md#L32-L46) 的分层思想，不强迫用户在高频思考过程中频繁执行重型的正式证据登记：

- **`InkClip`（轻量暂存切片）**：存放在工作区会话缓存空间（`InkClipTray`），生命周期默认跟随当前调查会话（可随时移除、清空，也可在被 Agent 引用提交时自动按需冻结对应的隐式轻量快照以保证对话历史可复现）；
- **`Ink SourceSpan`（正式来源证据）**：仅当某段手稿演绎或独立证明经用户确认值得进入永久数学知识地图时，才由用户显式提升登记。

### 4.2 `InkClip` 数据结构（候选）

```json
{
  "clip_id": "clip_01j...",
  "document_id": "ink_doc_...",
  "page_id": "page_2",
  "captured_head_seq": 184,
  "stroke_ids": ["s_101", "s_102", "s_109"],
  "bbox_world": { "x": 120.5, "y": 340.0, "w": 460.0, "h": 210.0 },
  "color_palette_used": ["#1c2b33", "#d63b2f"],
  "label": "我对 teacher_forced 与随机性的理解",
  "source_device": "ipad_inkpad | desktop",
  "created_at": "2026-12-04T18:55:00+08:00"
}
```

### 4.3 灵动交互与跨端直通设计

1. **套索悬浮微菜单（桌面 & 平板一致）**：
   - 在可编辑画板上套索圈选笔画后，选区上方弹出紧凑悬浮条：`[ 📌 收入暂存区 ]` `[ ⚡ 直接发给 Agent ]` `[ 改色 ]` `[ 删除 ]`（顺带一并解决 `issues/experiences.md` 中“套索后无法直接删除与统一改色”的既有体验痛点）。
2. **笔迹暂存托盘（`InkClipTray`）**：
   - 停靠于桌面端手稿画板底部 / Sandbox 输入框上方，以紧凑缩略图芯片（Chip）列出已暂存的 `1..N` 块笔迹切片（支持跨页、跨尝试手稿拼装，例如同时勾选「手稿 1 的积分法草稿」与「手稿 2 的归纳法受阻段」进行对比提问）；
   - 每个芯片支持勾选/取消勾选、悬停放大预览、点击回跳原手稿对应位置、双击写一句极短标签。
3. **平板 $\to$ 电脑一键直推（扩展现有局域网 WSS 通道）**：
   - 平板 InkPad 上套索圈选后点击「📌 送到电脑暂存区」，通过现有已认证的 WSS 写入信道发送轻量消息 `{ kind: "stage_ink_clip", document_id, page_id, head_seq, stroke_ids }`；
   - 电脑端同步确认对应 `head_seq` 落库后，Sandbox 输入区立刻亮出该笔迹缩略芯片，实现**“平板圈完、电脑即发”**的零断流体验。

---

## 5. 模块二：四维上下文自动打包（`InkAlignmentEnvelope`）与行为姿态芯片

当用户从暂存区选中 `InkClip`（或直接点击「投喂整页当前手稿」）提交给 Agent 时，前端与 Rust 后端自动封装统一输入包，**用户甚至可以不打一个字直接提交**：

### 5.1 四维上下文载荷

1. **视觉与几何笔迹层（由 `mathscape-ink-raster` 确定性生成）**：
   - **高分辨率局部裁剪 PNG**：精确按 `stroke_ids` 渲染所选笔迹（保留原始笔压与红/黑/蓝色彩语义，留 `24px` 安全白边，消除页面其他废算的视觉干扰）；
   - **整页定位缩略图 PNG**：原页低分辨率视图，用淡虚线框标出本次圈选区域所在位置，确保 Agent 不丢全局上下文；
   - **结构化几何元数据**：`bbox_world`、使用的颜色列表（提示 Agent 重点留意红笔/高亮笔迹处的自我标记）与 `captured_head_seq`。
2. **关联材料锚点层（复用 `NoteLink`）**：
   - 自动读取当前手稿的主关联目标（如教材习题的 `SourceSpan`、原文 Markdown 片段或刚入库的外部博客段落），以及该目标下关联的其他手稿尝试分支摘要（如「同一道题已有一份积分法手稿，当前是第二份归纳法尝试」）。
3. **用户行为姿态层（Intent Posture，一键芯片选择）**：
   - 取代抽象聊天，在提交栏提供 4 个极简行为芯片（支持根据当前上下文自动高亮推荐默认项）：
     - **`feynman_align`（听我演绎·帮我对齐）**：用户把对某概念/论文的理解画出来讲给 Agent 听。要求 Agent 先明确列出“你讲对的骨架”，再逐点指出偏差与缺失前提，禁止用大段重讲淹没用户原结构；
     - **`audit_gaps`（帮审漏洞 · RDTX 审债）**：用户提交自证/推导手稿。要求 Agent 严格区分**「局部执行笔误 / 变量绑定错位」**与**「隐含边界债务（`statement-Debt` / 越界反例）」**，可联动 `sage.probe` 给出可验证反例；
     - **`stuck_diagnose`（卡壳诊断 · 不剧透）**：用户演算受阻。要求 Agent 先做**算子可达性裁定**（手里现有工具到底够不够？是否漏了同节前序铺垫题？），按 L1 $\to$ L2 渐进点拨，绝不直接倒出完整解答；
     - **`compare_routes`（试错路线对比）**：用户提交受阻的替代方法手稿（如试数学归纳法）。要求 Agent 先修局部笔误，再推演为何修正后仍撞上结构性障碍，并与标准路线对比复杂度压缩差异。
4. **用户附加自然语言（可选）**：简短补充困惑或偏好（如“我想知道为什么这里不能用归纳法”）。

---

## 6. 模块三：Agent 多模态回应与「只读手稿叠加层（`AgentInkOverlay`）」

Agent 收到 `InkAlignmentEnvelope` 后，在同一回合内按需组合输出四类互补表达：
1. **结构化自然语言对账**（先确认正确部分，再精准拆解分叉点，支持跨学科虫洞折射解释）；
2. **调用 `sage.probe` 跑符号/数值验证或反例探针**（见提案 1）；
3. **调用 `scene.propose` 生成交互动画/矩阵步进/3D 子空间场景**（见提案 1）；
4. **调用新 MCP 工具 `ink.propose_overlay` 向用户手稿投放只读叠加层**。

### 6.1 两种克制的「Agent 生成手稿」形态

为避免合成手写字体难看、画歪或变相替用户包办完整解答，首版明确限定为两种高清晰矢量叠加形态：

#### 形态 A：红笔批注叠加层（`annotation_overlay`）
* **零污染原则**：绑定至本次提交的 `document_id + page_id + captured_head_seq`，作为独立只读 SVG 图层浮于用户笔迹之上（前端提供一键「显示/隐藏 Agent 批注」开关；若用户后续继续擦改该处笔迹，旧批注自动降为淡化历史态并提示“基于旧版本笔迹”）。
* **受控矢量原语**（Agent 只需输出基于归一化坐标 `[0, 1000]` 的声明式 JSON，由前端渲染为精美矢量标注，绝不让 Agent 盲画像素点阵）：
  - `callout_box` / `circle_highlight`：用红/琥珀/绿色虚线框精准圈出用户手稿中的具体符号或公式块（例如框出第 6 行的 $C_n^r$）；
  - `arrow`：连接两块相关笔迹，标出因果断层或等价对应；
  - `katex_margin_note`：在目标框旁附带一枚清晰紧凑的 KaTeX 边注卡片（如「随 $n-1$ 应改为 $C_{n-1}^r$」「注意：前向扫描无随机性，随机性在采样步」）。

#### 形态 B：留白演绎骨架（`faded_scaffold`）
* **触发场景**：当用户对一篇复杂材料（如 *Weight-Space Programming* 的整个前向与投影链）完全不知如何起笔做费曼演绎，或主动点击「给我一个演绎草稿框」时触发。
* **呈现形态**：在新建手稿页的底层生成不可擦除的浅蓝灰背景模板（结构框、输入输出箭头、关键矩阵维数标签、以及带有引导提示的空白手写区），用户在平板上直接往留白框里手写填推导，完成后一键提交触发 `feynman_align` 对齐检查。

---

## 7. 模块四：外部异构材料快照入库（Web 博客 / 网页论文 / 外部 Markdown）

为了让前沿工程技术博客（如 Astra 博客、Distill 文章、arXiv HTML、Math.SE 问答）与本地教材 PDF 在 Mathscape 中享有完全同等的知识网络公民权，在 `mathscape-artifact` 与 Desktop 导入流新增轻量通道。

### 7.1 摄取管线与不可变快照契约

```mermaid
flowchart LR
    IN["用户输入 URL 或拖入本地 .md"] --> FETCH["受控抓取与正文清洗器\n(去导航广告 / 保留公式、表格、图片与可选数据附件)"]
    FETCH --> FREEZE["mathscape-artifact\n写入不可变 Managed Markdown + 元数据快照\n(sha256 stable_id)"]
    FREEZE --> SIDE["自动挂载统一阅读与探索能力"]
    SIDE --> U1["Reader 渲染 + 高亮 + SourceSpan 定位"]
    SIDE --> U2["NoteLink 绑定平板手稿 & InkClipTray"]
    SIDE --> U3["可选接入预置 EMIR-PB 现象层 + user.ask 路线规划"]
```

### 7.2 关键设计约束

1. **来源不可变冻结（Anti-Link-Rot）**：
   - 外部 URL 一经导入，立刻保存清洗后的 `canonical_markdown`、原始 HTML 备份（可选压缩存档）、以及独立元数据 `{ source_kind: "web_article" | "external_markdown", source_url, fetched_at, title, authors, content_hash, attached_assets[] }`；
   - 后续所有 `SourceSpan`、手稿 `NoteLink` 与语义对齐都绑定到冻结后的 `sha256` Artifact ID，即使原网页日后 404 或改版，本地知识网络与手稿回链依然 100% 完整可读。
2. **公式与数据附件保留**：
   - 针对技术博客与 arXiv HTML，正文提取器需原生保留行内/块级 TeX 定界符（`$...$`、`$$...$$`、`\(...\)`、`\[...\]`）与 MathML/KaTeX 源码，并支持把文章自带的静态图片/SVG 本地化存入 Artifact Pool；对带公开 JSON 轨迹/实验表格的静态网页，支持用户按需勾选附加为同源附件。
3. **与预置种子网络无缝衔接**：
   - 外部文章导入后无需强制运行全本 Stage A/B 重扫描即可开始阅读与手稿演绎；用户选中文章核心段落或全文点击「基于预置网络规划探索路线」，即可直接走「`EMIR-PB` 现象匹配 $\to$ `user.ask` 3 问轻量摸底 $\to$ 分阶段路线图（含跨学科虫洞折射）」流程。

---

## 8. 分阶段交付切片与黄金验收用例

### Slice 1：外部材料快照入库 + 笔迹套索暂存区（`InkClipTray`）基础直通
- **交付范围**：
  1. `mathscape-artifact` 支持 URL / 本地 `.md` 冻结入库并在 Reader 打开，可直接建立 `NoteLink` 关联手稿；
  2. 桌面与平板画板套索悬浮菜单新增「收入暂存区」「删除」「改色」，支持将 `1..3` 块局部笔迹切片连同 4 选 1 意图芯片（`听我演绎 / 帮审漏洞 / 卡壳诊断 / 试错对比`）与 `NoteLink` 原文锚点自动打包发给 Sandbox Agent（经 `mathscape-ink-raster` 裁剪高质量局部图）。
- **黄金验收用例 1（外部博客 + 费曼演绎全链路）**：粘贴 `https://rikiyat.github.io/blog/weight-space-programming/` 一键冻结入库 $\to$ 关联手稿并在平板画出自己对 `teacher_forced` 与 $W' = W - \alpha v(v^\top W)$ 的理解草图 $\to$ 套索圈出其中一块标红疑问区域送到电脑暂存区 $\to$ 点「听我演绎·帮我对齐」零打字提交 $\to$ Agent 准确识别出“对前向确定性与采样随机性混淆”并给出精准纠偏。

### Slice 2：Agent 只读手稿批注叠加层（`AgentInkOverlay`）与跨端实时同步
- **交付范围**：新增 MCP 工具 `ink.propose_overlay` 与前端可开关 SVG 批注层（红圈 / 箭头 / KaTeX 边注），同步支持平板端实时看到电脑侧生成的只读批注叠加层。
- **黄金验收用例 2（手稿审债红笔批注）**：导入《母函数》习题一第 8 题归纳法受阻手稿，点击「试错路线对比」后，Agent 在原手稿第 6 行 $C_n^r$ 位置精准叠加红圈与 KaTeX 边注「随 $n-1$ 应改为 $C_{n-1}^r$」，并在下方给出“修正后帕斯卡拆项仍漂出 $\frac{1}{k+2}$ 导致归纳假设不封闭”的结构诊断；原笔迹丝毫无损，一键可隐藏批注层。

### Slice 3：留白演绎骨架（`faded_scaffold`）与提案 1 全联动
- **交付范围**：支持 Agent 生成留白推导骨架底图供用户在平板手写填空；在同一回合中打通「手稿批注叠加 + `sage.probe` 验算卡片 + `Scene IR` 交互动画」三联回应。

---

## 9. 待用户拍板决策项

| 编号 | 决策项 | 推荐默认值 |
| --- | --- | --- |
| **FA-D1** | `InkClipTray` 中被发送给 Agent 的临时笔迹切片，是否自动在后台生成轻量不可变快照以保证历史对话长期可回看？ | **推荐自动生成隐式历史快照**（标记为 `ephemeral_dialogue_snapshot`，不污染用户的“手工命名快照列表”，但确保对话记录永不悬空） |
| **FA-D2** | `AgentInkOverlay` 批注层的坐标定位精度依赖多模态模型读图，若出现轻微偏移怎么兜底？ | 后端在渲染裁剪图给模型时**叠加不可见或边缘刻度的 `[0..1000]` 辅助参考网格**，并在前端支持用户轻拖微调批注锚点或点击展开为侧边批注列表 |
| **FA-D3** | 外部 URL 抓取器放在 Rust 桌面后端（`reqwest` + HTML-to-Markdown 清洗），还是复用外部工具/可选无头渲染处理重度 JS 博客？ | **首版用 Rust 原生 HTTP 抓取 + 可读性清洗**（覆盖 90% 静态博客、GitHub Pages、arXiv HTML，零额外重依赖）；遇到强 JS 渲染页允许用户手动粘贴 Markdown 或用浏览器另存 HTML 拖入 |
| **FA-D4** | 平板端是否需要同步渲染 Agent 的只读红笔批注叠加层（`AgentInkOverlay`）？ | **强烈建议在 Slice 2 同步到平板只读图层**——这样用户不用离开平板，对照红笔圈点就能直接接着改写下一版演绎 |
| **FA-D5** | 与提案 1 的开发排期先后关系？ | **建议优先交付本提案 Slice 1（外部入库 + `InkClipTray` + 意图芯片打包）与提案 1 Slice 1（`mathscape-tool-sage`）**，两者互不阻塞且可并行推进，合拢后立刻构成日常高频刚需闭环 |
