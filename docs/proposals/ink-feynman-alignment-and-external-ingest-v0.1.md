# 手稿驱动的费曼演绎对齐工作流与外部材料摄取提案 v0.1

状态：开发提案草案（2026-12-04 初稿；2026-12-05 修订：模块四初版已落地，模块一至三升级为「小π统一交互 + 平板独立提交闭环 + 对话流与沙箱解耦」）。本文承接 [手稿融入 Mathscape 笔记本提案 v1](ink-notebook-integration-v1.md) 与 [核心工作流基础设施扩展草案 v0.1](core-workflow-foundations-extension-v0.1.md)，把**用户手稿及局部套索笔迹**升级为驱动 Agent 深度理解与认知对齐的一等交互中枢，并补齐**外部网页/博客/Markdown 材料入库**通道；与[SageMath 计算探针与声明式交互数学场景提案 v0.1](sage-probe-and-interactive-scene-v0.1.md) 互为表里。

---

## 1. 目标与背景（来自真实学习验证的核心痛点）

在连续多日的真实数学学习（《母函数》定理自证与课后习题攻坚、前沿技术博客 *Weight-Space Programming* 的跨学科解构）中，我们发现单纯依赖“阅读器 + 文本聊天框”存在四个核心断层：

1. **「提问悖论」：缺乏上下文时，用户往往提不出精准的问题**
   - 当学习者面对不熟悉的前沿方法（例如 Astra 如何用 `teacher_forced` 抓取激活并做均值差分，再转为秩一修正算子 $W' = W - \alpha v(v^\top W)$）时，大脑中的理解往往是局部正确、局部错位、局部模糊的混合态。用纯文字逐句发问不仅费力，而且常常因为遗漏关键前提导致多轮错位沟通。
   - **破局核心（「手稿 + 费曼演绎」对齐）**：相比憋着想问题，**让用户直接把自己当前的认知结构画在手稿上“演绎”给 Agent 看**具有双重高价值：
     - **对 Agent**：手稿拥有纯文本难以企及的信息带宽——精确数学符号、空间因果箭头、分块括号、以及**颜色语义**（如黑笔推演、红笔标出“似乎”“存疑”或关键假设），能让 Agent 一眼透视用户完整的心智模型及精确分叉点；
     - **对用户**：把模糊印象整理成可向他人讲清楚的手稿演绎，本身就是强思考、强自检（费曼学习法与 ICAP 建构层级），彻底守住 Mathscape **“引导思考而非替代思考”** 的底线。
2. **「认知连续性」断层：平板草稿推演卡壳时，不能强迫用户放下笔回电脑操作**
   - 围绕课本习题或工程数学细节做推演时，用户的理解、疑惑与卡壳点实时凝聚在手中的平板草稿纸上。如果圈选完笔迹还要放下 Apple Pencil 去摸电脑鼠标点发送、切换沙箱窗口，心流立刻被打断。
   - **目标体验**：用户**仅靠手中的平板即可独立完成**「圈选局部笔迹 $\to$ 打包投喂给机器人小π $\to$ 选择反馈姿态与续聊/新对话 $\to$ 提交触发」，PC 侧大屏自动唤醒小π工作台呈现深度文本对账、验证与交互动画，平板侧则静默接收只读红笔批注，实现**抬头看大屏开解、低头接着写下一轮推演**的双屏连续心流。
3. **Agent 能力分散，缺少统一的跨端视觉心智锚点**
   - 未来系统将同时具备手稿对齐、图谱挖掘、SageMath 符号/数值验算、交互动画演示与红笔批注。对用户而言，这些能力本质上都归属于同一个智能伙伴——**机器人小π（Pi-Automaton）**。
   - 将小π从 PC 端浮标移植到平板端，使其在平板作为「拖放接收口 + 暂存袋 + 状态灯」，在 PC 侧作为「统一多模态输出工作台（文本 / 图谱芯片 / Sage 探针 / 动画场景）」，能以极简心智承载复杂能力。
4. **前沿学习入口与对话归属的历史束缚**
   - 一方面，现代工程师与研究者的困惑源头大量来自技术博客 URL 与外部 Markdown（此缺口已在 2026-12-05 通过模块四初版补齐，详见 §7）；
   - 另一方面，当前 Agent 对话历史临时寄生在「沙箱（Sandbox）」隔离副本下。需要明确：**沙箱仅是开发/调试阶段用于保护既有数据的可选隔离工作区，Agent 对话与手稿交互流本身属于普通 Workspace 的一等能力**，新设计必须与 `SandboxHome` 解耦，确保未来平滑回归主 Workspace。

### 1.1 非目标（Non-goals）

- 本提案**不**改变“用户主动触发”原则——探索书写期间小π默认静默，绝不未经点击弹窗打断思考；
- 本提案**不**允许 Agent 直接修改或覆盖用户的 `InkDocument` 原始笔迹流（Agent 批注永远处于独立的只读叠加层）；
- 本提案**不**在平板端塞入冗长的多轮聊天记录、代码面板或重型交互实验台——平板保持纯净草稿纸本色，重展示与交互统一归 PC 侧小π工作台；
- 本提案首版**不**做全网爬虫或自动跟踪网页实时更新——外部网页按抓取时刻冻结为不可变内容快照，确保 `SourceSpan` 回链永不漂移。

---

## 2. 当前事实与缺口对照（2026-12-05 更新）

| 领域 | 当前代码库事实 | 剩余缺口 |
| --- | --- | --- |
| 笔迹套索 | `frontend/src/ink/lasso.ts` 与 `canvas.ts` 已实现高精度笔画级套索（>50% 采样点命中、实时选区光晕、`selectedStrokeIds` 有序集） | 缺少**实时可编辑手稿上的套索悬浮微菜单**（改色/删除/收进小π）与**拖向小π吸附打包**交互 |
| 机器人小π视觉资产 | `frontend/src/sandbox/pi-mascot.ts` 已具备零依赖内联矢量 SVG（`createPiMascotSvg`），原生支持 `obsidian / parchment / slate` 三主题配色与 `.is-busy` 星芒动画 | 仅挂载于 PC 端沙箱浮标与主题卡片；尚未移植至平板 `frontend/src/ink/pad.ts`，也尚未承载暂存袋角标与多模态产出卡 |
| 跨端同步通道 | `apps/mathscape-desktop/src/ink_lan.rs` + `frontend/src/ink/pad-transport.ts`（`mathscape-ink-lan-2`）已实现认证 WSS 双向同步与题干卡推送 | 尚未扩展平板独立提交小π任务（`stage_ink_clip` / `submit_pi_turn`）、状态回传（`pi_turn_status`）及只读叠加层回推（`pi_overlay_push`）消息 |
| 对话引擎与上下文注入 | `mathscape-sandbox/src/dialogue.rs` 已有 `DialogueThread`（逻辑线程）+ `HarnessThreadBinding`（底层持久会话）；`sandbox_continuity.rs` 与 `sandbox_dialogue.rs` 已有 `SkillPack`（`sha256` 缓存前缀）、`WorkspaceDigest` 与 `<mathscape_turn_context>` 结构化注入；`mathscape-ink-raster` 已支持服务端自由笔迹光栅化 | 对话存储与调度当前耦合在 `SandboxHome`；缺少抽象到任意 `workspace_root` 的对话服务，以及将「局部笔迹裁剪图 + 颜色 + `NoteLink` + 4 种行为姿态」经 `mathscape.ink_alignment` note 投递的完整链路 |
| Agent 回应到画布与大屏 | 对话流支持 Markdown 与地图 `Cite` 芯片；`mathscape-mcp/src/tools/ink.rs` 支持读取手稿图像 | 缺少 PC 侧小π多模态产出卡片绑定（Sage 探针卡 / Scene 动画卡），以及向手稿输出只读**矢量批注叠加层（Overlay）**与**留白演绎骨架（Faded Scaffold）**的契约 |
| 外部材料摄取与研读 | **已落地初版（2026-12-05）**：统一顶栏「`＋ 导入材料 ▾`」、本地 `.md` 导入/拖拽、静态网页快照（含 TUN Fake-IP 兼容、Distill 与交互式 `<figure>` 降噪）、纳入研读模式与零 Token `scaffold_markdown_outline` 章节骨架入图 | 后续按需补充同源 JSON 数据附件附加与 `EMIR-PB` 预置网路线规划一键联动 |

---

## 3. 核心交互闭环设计（双屏分工 + 小π中枢）

```mermaid
flowchart TD
    EXT["外部入口：统一「＋ 导入材料 ▾」\n本地 PDF / .md / 静态网页快照"] -->|"冻结为不可变 Managed Markdown\n一键按标题生成研读章节骨架"| READ["PC 侧阅读器 & 地图研读透镜\n(NoteLink 绑定手稿)"]
    READ -->|"推题干 / 关联锚点"| INK["平板 InkPad (纯净草稿纸)\n自由推演、还原细节或费曼演绎"]
    INK -->|"套索圈选核心笔迹\n拖进边缘「小π」热区或点悬浮条"| PI_PAD["平板「小π」(接收口 + 暂存袋 + 状态灯)\n选择 4 姿态气泡 + 续聊/新对话 + 可选语音短句"]
    PI_PAD -->|"经 WSS (mathscape-ink-lan-2) 独立提交\n全程不碰 PC 键鼠"| SVC["Workspace 原生对话服务 (与沙箱解耦)\n裁剪高精局部图 + 注入 Skill & mathscape_turn_context"]
    SVC --> AG["Mathscape Agent (小π引擎)\n读笔迹图 + 查知识图谱/原文 + 可选网络挖掘/Sage 验算"]
    AG --> STAGE["PC 侧「小π大屏工作台」(自动唤醒流式展示)\n① 结构化文字对账与图谱芯片\n② SageMath 数值/符号验证卡\n③ Scene IR 交互动画舞台"]
    AG --> OVERLAY["可选：AgentInkOverlay\n只读红笔批注层 / 留白演绎骨架"]
    OVERLAY -.->|"经 WSS 静默回传平板原笔迹，一键可显隐"| INK
    STAGE -.->|"抬头看懂大屏讲解与验证，低头继续写下一轮"| INK
```

---

## 4. 模块一：跨端「机器人小π」与笔迹套索暂存袋（`InkClipTray`）

### 4.1 区分「临时演绎切片（`InkClip`）」与「正式来源证据（`Ink SourceSpan`）」

沿用 [手稿融入提案 v1](ink-notebook-integration-v1.md#L32-L46) 的分层思想，不强迫用户在高频思考过程中频繁执行重型的正式证据登记：

- **`InkClip`（轻量暂存切片）**：由小π暂存袋保管，生命周期默认跟随当前工作区对话上下文（可随时移除、清空；被提交给小π时自动在后台生成隐式轻量不可变快照，确保历史对话回看永不悬空）；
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
  "created_at": "2026-12-05T17:45:00+08:00"
}
```

### 4.3 以「小π」为核心的平板独立交互与防误触设计

直接复用 [pi-mascot.ts](file:///Users/wangjiajie/software/lean4_exp/mathscape/frontend/src/sandbox/pi-mascot.ts) 的矢量 SVG 将小π移植到平板 `pad.ts`，与桌面端形成统一视觉语言：

1. **平板常驻小π徽章（接收口 + 暂存袋 + 状态灯）**：
   - 可轻拖贴靠在平板画布四角（默认右下/右上不遮笔锋），不占用整条底部工具栏；
   - **暂存袋角标**：每收进一块 `InkClip`，小π角标显示数量（`1`、`2`…），轻点小π即可展开已打包的切片缩略预览（支持跨页/跨手稿拼装、单个移除或清空）；
   - **状态灯语义**：空闲静默；拖放靠近时外圈发光张开接收态；提交思考中播放星芒呼吸动画；执行 Sage 验算或生成动画时显示轻态徽标；PC 侧回应就绪时亮起柔和金边提示。
2. **拖放投喂（Drag-to-π）与防误触边界**：
   - 套索圈选笔迹后，选区支持两种自然手势：
     - **在纸面内部拖动** $\to$ 正常平移排版原笔迹；
     - **拖入边缘小π的发光吸附热区** $\to$ 自动切换为「**复制打包切片给小π**」（出现轻柔吸附反馈，松手后**原笔迹留在纸面原位不动**，仅将其 `stroke_ids` 切片收入小π或直接弹出发送浮层）。
   - 同时，选区上方始终提供零误触的紧凑悬浮微菜单：`[ 📌 收进小π ]` `[ ⚡ 交给小π ]` `[ 改色 ]` `[ 删除 ]`（顺带彻底解决套索后统一改色与删除痛点）。
3. **平板独立提交浮层（笔不离手完成全流程）**：
   - 点击 `[ ⚡ 交给小π ]` 或点击已装有切片的小π，在旁弹出紧凑浮层：
     - **4 个姿态气泡**（单选，按当前手稿/关联材料智能预高亮默认项）；
     - **上下文连续性开关**：`[ 续聊当前 ]` / `[ 开新对话 ]`（明确交由用户决策，记住上次习惯；想让小π干净审证时一点即切新线程）；
     - **可选一句话补充输入框**（天然支持 iPad 语音转文字口述困惑，不填也可零打字直接发送）；
     - **`[ 发给小π ]` 主按钮**：确认当前 `head_seq` 同步落库后，通过扩展局域网 WSS（`mathscape-ink-lan-2`）消息 `{ type: "submit_pi_turn", request_id, clips, posture, thread_mode: "continue" | "new", note_text? }` 直接触发 PC 端小π开始推理。
4. **桌面端一致体验**：
   - 桌面手稿画板共享同一套套索微菜单与小π暂存袋，用户在电脑上圈选或从平板推来的切片在两端保持同一份状态视图。

---

## 5. 模块二：四维上下文自动打包、双层姿态传递与 Workspace 原生对话架构

### 5.1 四维上下文载荷（`InkAlignmentEnvelope`）

当用户从平板或桌面提交给小π时，Rust 后端自动封装统一输入包（用户可零打字提交）：

1. **视觉与几何笔迹层（由 `mathscape-ink-raster` 确定性生成）**：
   - **高分辨率局部裁剪 PNG**：精确按 `stroke_ids` 渲染所选笔迹（保留原始笔压与红/黑/蓝色彩语义，留 `24px` 安全白边，消除页面其他废算的视觉干扰）；
   - **整页定位缩略图 PNG**：原页低分辨率视图，用淡虚线框标出本次圈选区域所在位置，确保 Agent 不丢全局上下文；
   - **结构化几何元数据**：`bbox_world`、使用的颜色列表（提示 Agent 重点留意红笔/高亮笔迹处的自我标记）与 `captured_head_seq`。
2. **关联材料锚点层（复用 `NoteLink`）**：
   - 自动读取当前手稿的主关联目标（教材习题 `SourceSpan`、原文 Markdown 片段或刚入库的外部博客章节单元），以及同一目标下关联的其他手稿尝试分支摘要（如「同一道题已有一份积分法手稿，当前是第二份归纳法尝试」）。
3. **用户行为姿态层（Intent Posture，4 选 1 气泡）**：
   - **`feynman_align`（演绎对齐）**：用户把对某概念/论文/工程细节的理解画出来讲给小π听。要求小π先明确列出“你讲对的骨架”，再逐点指出偏差与缺失前提，禁止用大段重讲淹没用户原结构；
   - **`audit_gaps`（帮审漏洞 · RDTX 审债）**：用户提交自证/推导手稿。要求小π严格区分**「局部执行笔误 / 变量绑定错位」**与**「隐含边界债务（`statement-Debt` / 越界反例）」**，按需联动 `sage.probe` 给出可验证反例；
   - **`stuck_diagnose`（卡壳点拨 · 不剧透）**：用户演算受阻。要求小π先做**算子可达性裁定**（手里现有工具够不够？是否漏了前序铺垫？），按 L1 $\to$ L2 渐进点拨，绝不直接倒出完整解答；
   - **`compare_routes`（路线对比）**：用户提交受阻的替代方法手稿（如试数学归纳法）。要求小π先修局部笔误，再推演为何修正后仍撞上结构性障碍，并与标准路线对比复杂度压缩差异。
4. **用户附加自然语言（可选）**：口述或简短文字补充困惑（如“这里我卡在怎么把均值差分写成投影算子”）。

### 5.2 姿态的传递架构：Skill 定规范 + `<mathscape_turn_context>` 传本轮信号

结合现有 [skill_pack.rs](file:///Users/wangjiajie/software/lean4_exp/mathscape/apps/mathscape-desktop/src/skill_pack.rs) 与 [sandbox_dialogue.rs](file:///Users/wangjiajie/software/lean4_exp/mathscape/apps/mathscape-desktop/src/sandbox_dialogue.rs) 的成熟基础设施，采用**双层分工**（既保前缀缓存与版本审计，又不污染聊天记录）：

1. **稳定方法论层（`SkillPack`）**：
   - 在 `skills/mathscape-worknet/references/ink-alignment-postures.md`（或同根独立 `skills/mathscape-ink-coach/SKILL.md`）中沉淀 4 种姿态的完整行为纪律、禁止项与工具联动规程（何时读图、何时查网、何时调 `sage.probe` / `scene.propose` / `ink.propose_overlay`）；
   - 由现有 `SkillPack` 统一计算 `sha256`、注册给 Codex/OpenCode 并在首轮/版本更新时提醒重读，享受跨轮前缀缓存。
2. **动态逐轮信号层（复用现有 `ContextNote` + `<mathscape_turn_context>`）**：
   - 与现有 `mathscape.user_answer`、`mathscape.workspace_delta` 走同一条结构化注入通道：每次提交 `InkAlignmentEnvelope` 时，往本轮 `extra_notes` 写入一条 `key = "mathscape.ink_alignment"` 的紧凑结构化 note，包含：
     - `posture` 枚举值 + 1–2 句硬约束提醒（防模型偷懒未读 reference）；
     - 切片裁剪图与整页缩略图的本地只读路径、`document_id / page_id / head_seq / colors`；
     - 自动带入的 `NoteLink` 目标 `object_id` 与原文锚点摘要。
   - 用户可见的 `transcript.jsonl` 仅保留清爽的切片卡片、姿态徽标与用户口语补充，绝不塞入几百字的系统 Prompt。

### 5.3 对话线程管理与沙箱彻底解耦（Workspace-Native Dialogue Service）

- **明确沙箱边界**：Sandbox 的本意仅是开发/试验阶段保护既有工作区数据的隔离副本，**对话流与小π并非沙箱附属品**，终局将回归普通 Workspace。
- **两层线程模型解耦复用**：沿用并抽离 `DialogueThread`（Mathscape 逻辑线程，以 `transcript.jsonl` 为真相源）+ `HarnessThreadBinding`（底层 Codex/OpenCode 持久 thread + `WorkspaceDigest` 自动同步「自上轮以来手稿/图谱变化」），但将存储与调度接口抽象为面向任意 `workspace_root` 的 **`PiDialogueService`**：
  - 开发调试阶段：若当前处于沙箱窗口，默认挂载该沙箱副本的对话目录；
  - 回归普通工作区阶段：直接挂载主 Workspace 下的 `.mathscape/dialogues/`（配合 `propose_changes` 仅写 staged 草案的既有安全边界），**平板协议、小π交互、姿态注入与多模态产出层零修改复用**。
- **把连续性控制权交给用户**：
  - **`续聊当前`（默认）**：继续当前活跃 `DialogueThread`，保留前序背景、已查过的图谱节点与上一轮认知误区，同时经 `WorkspaceDigest` 自动感知手稿新增/修改了哪些内容；
  - **`开新对话`（一键切换）**：在同一工作区内开启新的 `DialogueThread`，清空历史聊天上下文（防止旧思路先入为主，适合换题或独立审证），同时完整保留当前工作区内的所有材料、手稿与暂存提案。

---

## 6. 模块三：PC 侧「小π大屏工作台（Pi Stage）」与只读手稿叠加层

小π收到 `InkAlignmentEnvelope` 后，**PC 端小π工作台自动唤醒（或脉冲展开）**，在同一回合内将多模态能力统一绑定在「小π」这一张回应流中，避免能力散落在不同孤立窗口：

1. **结构化自然语言对账卡**：先列“讲对的骨架”，再逐点拆解分叉点；内嵌地图对象与原文引用芯片，点击即可在地图或 Reader 中高亮跳转；
2. **SageMath 计算探针卡（联动提案 1）**：调用 `sage.probe` 后，在小π本轮回复下直接挂出可折叠代码 + 数值/符号验证结果或反例卡片，支持用户在 PC 大屏上交互微调探针参数；
3. **交互数学动画卡（联动提案 1）**：调用 `scene.propose` 后，在小π本轮回复下呈现内嵌预览，一键放大至 PC 主舞台进行步进演示/3D 交互；
4. **只读手稿叠加层（`AgentInkOverlay`，经 MCP `ink.propose_overlay` 输出）**：同步呈现在桌面手稿与平板草稿纸上。

### 6.1 两种克制的「小π生成手稿」形态

为避免合成手写字体难看、画歪或变相替用户包办完整解答，首版明确限定为两种高清晰矢量叠加形态：

#### 形态 A：红笔批注叠加层（`annotation_overlay`）
* **零污染原则**：绑定至本次提交的 `document_id + page_id + captured_head_seq`，作为独立只读 SVG 图层浮于用户笔迹之上（桌面与平板均提供一键「显示/隐藏小π批注」开关；若用户后续继续擦改该处笔迹，旧批注自动降为淡化历史态并提示“基于旧版本笔迹”）。
* **受控矢量原语**（小π只需输出基于归一化坐标 `[0, 1000]` 的声明式 JSON，由前端渲染为精美矢量标注，绝不盲画像素点阵）：
  - `callout_box` / `circle_highlight`：用红/琥珀/绿色虚线框精准圈出用户手稿中的具体符号或公式块（例如框出第 6 行的 $C_n^r$）；
  - `arrow`：连接两块相关笔迹，标出因果断层或等价对应；
  - `katex_margin_note`：在目标框旁附带一枚清晰紧凑的 KaTeX 边注卡片（如「随 $n-1$ 应改为 $C_{n-1}^r$」「注意：前向扫描无随机性，随机性在采样步」）。

#### 形态 B：留白演绎骨架（`faded_scaffold`）
* **触发场景**：当用户对一篇复杂材料（如 *Weight-Space Programming* 的整个前向与投影链）完全不知如何起笔做费曼演绎，或主动在平板/PC 上请小π「给我一个演绎草稿框」时触发。
* **呈现形态**：在新建手稿页的底层生成不可擦除的浅蓝灰背景模板（结构框、输入输出箭头、关键矩阵维数标签、以及带有引导提示的空白手写区），用户在平板上直接往留白框里手写填推导，完成后拖给小π触发 `feynman_align` 对齐检查。

---

## 7. 模块四：外部异构材料快照入库与研读打通（✅ 初版已落地）

> **实现进展（2026-12-05）**：已完成统一顶栏「`＋ 导入材料 ▾`」入口、本地 `.md` 导入/拖拽、静态网页抓取与清洗（支持 macOS TUN Fake-IP 代理、Distill `<d-article>` / `<d-footnote>` / `<d-front-matter>`、交互式 `<figure>` 通用降噪与无障碍 `aria-label` 恢复）、纳入研读模式（`LearningView`）以及零 Token 确定性章节骨架入图（`scaffold_markdown_outline`）。

### 7.1 摄取管线与不可变快照契约

```mermaid
flowchart LR
    IN["统一入口「＋ 导入材料 ▾」\nPDF / 本地 .md / 网页 URL"] --> FETCH["受控抓取与正文清洗\n(TUN Fake-IP 兼容 / 去导航广告 / 交互图降噪 / 保留公式表格与本地图片)"]
    FETCH --> FREEZE["mathscape-artifact\n写入不可变 Managed Markdown + 原始 HTML 归档\n(sha256 stable_id)"]
    FREEZE --> SIDE["自动挂载统一阅读与研读能力"]
    SIDE --> U1["Reader 渲染 + 块级锚定 + SourceSpan"]
    SIDE --> U2["一键按标题生成研读章节骨架 (零 Token)"]
    SIDE --> U3["NoteLink 绑定平板手稿 & 小π演绎对齐"]
```

### 7.2 后续增量项（按需演进）

1. **同源数据附件勾选**：对带公开 JSON 轨迹或基准数据的静态技术博客（如 `data-src="assets/traces/*.json"`），允许用户按需勾选附加为同源只读附件供小π深挖；
2. **与预置种子网络一键衔接**：支持对外部文章核心章节一键触发「基于预置网络规划探索路线」（`EMIR-PB` 现象匹配 $\to$ `user.ask` 轻量摸底 $\to$ 跨学科虫洞折射路线图）。

---

## 8. 分阶段交付切片与黄金验收用例

### Slice 1a：小π移植上平板 + 双端套索微菜单与拖放暂存袋
- **交付范围**：
  1. 将 `pi-mascot.ts` 移植到平板 `pad.ts`，实现可贴边停靠的平板小π徽章（接收发光态、切片角标、思考星芒态、结果就绪提示）与展开式 `InkClipTray` 暂存袋；
  2. 桌面与平板画板套索选中后弹出紧凑微菜单 `[ 📌 收进小π ]` `[ ⚡ 交给小π ]` `[ 改色 ]` `[ 删除 ]`；支持「纸面拖动 = 平移笔迹，拖入边缘小π热区 = 复制打包切片（原笔迹不动）」。

### Slice 1b：平板独立提交闭环 + Workspace 原生对话解耦 + 4 姿态注入
- **交付范围**：
  1. 将对话线程存储与调度抽象为面向任意 `workspace_root` 的 `PiDialogueService`（现阶段兼容路由到活跃沙箱副本，同时支持普通 Workspace 无缝切换）；
  2. 扩展 `mathscape-ink-lan-2` WSS 协议（`stage_ink_clip` / `submit_pi_turn` / `pi_turn_status`），支持在平板上选定 4 姿态气泡 + `续聊当前 / 开新对话` 开关 + 可选口语补充，**完全独立发起提交**；
  3. 后端经 `mathscape-ink-raster` 渲染高精局部裁剪图 + 整页缩略图，将 4 姿态方法论写入 `skills/` 并将本轮 `InkAlignmentEnvelope` 经 `<mathscape_turn_context>`（`mathscape.ink_alignment`）注入 Agent；
  4. PC 端收到平板提交后自动唤醒小π工作台流式输出，平板侧小π实时同步思考/完成状态。
- **黄金验收用例 1（外部博客 + 平板独立费曼演绎全链路）**：打开已入库的 *Weight-Space Programming* 博客并关联手稿 $\to$ 在平板画出对 `teacher_forced` 与 $W' = W - \alpha v(v^\top W)$ 的理解草图 $\to$ 笔不离手，套索圈出标红疑问区拖进角落小π $\to$ 点「演绎对齐」+「续聊当前」直接提交 $\to$ PC 端小π工作台自动展开并准确指出“前向确定性与采样随机性混淆”，平板小π星芒转金边提示已就绪。

### Slice 2：小π只读红笔批注叠加层（`AgentInkOverlay`）与跨端实时回传
- **交付范围**：新增 MCP 工具 `ink.propose_overlay` 与 WSS `pi_overlay_push`，在桌面与平板原手稿之上叠加只读矢量批注层（红圈 / 箭头 / KaTeX 边注），支持一键显隐与笔迹修改后的旧版本自动淡化提示。
- **黄金验收用例 2（手稿审债红笔批注）**：在平板书写《母函数》习题一第 8 题归纳法受阻手稿 $\to$ 圈选关键推导段交给小π选「路线对比」+「开新对话」 $\to$ PC 端小π给出结构障碍诊断，同时平板原手稿第 6 行 $C_n^r$ 位置自动浮现红圈与 KaTeX 边注「随 $n-1$ 应改为 $C_{n-1}^r$」，原笔迹丝毫无损，一键可隐藏批注后接着写新推导。

### Slice 3：留白演绎骨架（`faded_scaffold`）与 PC 侧小π多模态舞台联动（提案 1 合龙）
- **交付范围**：支持小π生成留白推导骨架底图供平板手写填空；在 PC 侧小π单轮回复中统一挂接「文字对账 + `sage.probe` 交互验算卡 + `Scene IR` 动画预览/主舞台展开 + 平板红笔批注」完整多模态联动。

---

## 9. 设计决策记录与拍板项

| 编号 | 决策项 | 当前结论 / 推荐默认值 | 状态 |
| --- | --- | --- | --- |
| **FA-D1** | 对话服务与沙箱（Sandbox）的归属关系 | **已确认解耦**：沙箱仅为开发/大实验期的可选隔离副本；小π对话引擎面向抽象 `workspace_root` 实现，未来平滑回归普通 Workspace 零返工 | **已拍板** |
| **FA-D2** | 平板与 PC 的职责分工与操作连续性 | **已确认双屏分工**：平板独立完成圈选、拖入小π打包、选姿态、`续聊/新对话` 切换与发起提交（不碰 PC 键鼠）；PC 侧小π工作台自动唤醒承载深度文本、Sage 探针与动画大屏输出，平板只收状态灯与只读红笔批注 | **已拍板** |
| **FA-D3** | 4 种姿态如何传递给 Agent | **已确认双层架构**：稳定方法论沉淀于 `skills/`（享受 `SkillPack` 缓存与 `sha256` 审计），本轮姿态枚举、切片图路径与 `NoteLink` 锚点通过 `<mathscape_turn_context>`（`mathscape.ink_alignment`）注入，不污染 `transcript.jsonl` | **已拍板** |
| **FA-D4** | 临时笔迹切片提交后的历史可回看保障 | **推荐自动生成隐式历史快照**（标记为 `ephemeral_dialogue_snapshot`，不污染手工命名快照列表，但确保历史对话与红笔批注回链永不悬空） | 待开工确认 |
| **FA-D5** | `AgentInkOverlay` 多模态读图坐标精度兜底 | 后端渲染裁剪图给模型时**叠加边缘 `[0..1000]` 辅助刻度参考**，前端支持批注卡片降级为侧边列表并允许轻拖微调锚点 | 待 Slice 2 确认 |
| **FA-D6** | 与提案 1（Sage / Scene）的推进节奏 | 外部材料入库与研读骨架已完成；接下来先落地 **Slice 1a（平板小π + 套索微菜单 + 拖放暂存袋）** 与 **Slice 1b（平板独立提交 + 解耦对话流 + 4 姿态注入）**，随后并行推进提案 1 的 `mathscape-tool-sage` 并统一挂接到 PC 侧小π工作台 | **已拍板** |
