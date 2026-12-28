# 设计提案与状态索引

[首发路线图](../roadmap.md) · [开发清单、前置和验收](../backlog.md) · [架构](../architecture.md) · [语义写契约](../semantic-write-contract.md)

以 #123 为盘点起点，当前已同步至 `main@d9347cb`（#154）。这里记录提案负责的范围和剩余工作的去向。**任务状态只在开发清单维护**。历史稿中的未来式、阶段号与说明性样例不能直接作为运行时承诺。表中“已接通 / 已合入”表示存在实现路径，发行包和真机仍按对应任务验收。

## 首发专题

| 提案 | 当前边界 | 去向 |
| --- | --- | --- |
| [从问题出发的学习体验](learner-guided-study-v0.1.md) | 六批总提案。第 1（#132）、2（#134）、3（#135/#142）、5（#143）、6（#144）批已合入主干；第 4 批（手稿摘录）回归中 | [六批进度](../backlog.md#学习体验) · [路线与摘录的定位](learner-guided-study-v0.1.md#3-路线与摘录共用的位置约定) |
| [小π对话与学习工作区](pi-dialogue-workspace-v0.1.md) | PI-1（#149）、PI-2（#150）、PI-3（#151）均已合入：对话列表与回收站、流式 KaTeX 与工具时间轴、数学 `/` 指令与多段选区批注 | R8 随候选包回归 |
| [EMIR 核心写入](emir-proposal-coverage-v0.1.md) | E0 裁决，E1（#125）–E5（#138/#139）写入矩阵与联测均已合入 | R8 复核 |
| [扩图流程 v0.2](expansion-flow-v0.2.md) | V1–V5 已定，R3（#130）、F1（#132）、C1（#140）、C2（#152）已合入；读者决定是否梳理、提议入图和接受条目 | R9 陌生用户试跑验证边界 |
| [扩图时机与流程](expansion-action-charter-draft-v0.1.md#preview-flow) | 原预案保留，§6 第 3 行由 v0.2 取代，其余仍有效 | F0–F1 |
| [用户参与子图设计](participatory-subgraph-v0.1.md) | C1（#140）与 C2（#152）已合入，先用自由手稿、共识草稿与文字表达，独立子图编辑器延后评估 | R8 / R9 验收 |
| [平板离开后续写](ink-resume-v0.1.md) | H1（#124）、H2（#126）与跨设备流优化（#141）已合入，待 H3 真机验证 | H3 |
| [问题与学习地图](inquiry-anchored-learning-map-v0.1.md) | 切片 1–5 均已落地（#120/#123/#130/#136/#137/#153/#154），含宽屏地图联动分屏审核与接受前修订回传 | R6a；切片 6 探索与查阅透镜待评估 |

## 已有主线与保留项

| 提案 | 已有能力与证据 | 去向 |
| --- | --- | --- |
| [取材 v0.1](inquiry-curation-v0.1.md) | 首版及 §9 资料区已落地，见 [取材回合](../../apps/mathscape-desktop/src/sandbox_dialogue/curation.rs) | F1、学习体验第二批、R8 回归独立取材及正式证据边界 |
| [资料工作台 v0.2](inquiry-curation-v0.2.md) | #118 E/F、#121 G 已合入，#123 加入父级只读继承和子级冻结 | R8 验证切换时读取范围，父级共享资料列表按试用反馈补 |
| [手写输入](handwriting-input-infrastructure-v1.md) | P0 至 P3.1.1 已落地，见 [平板测试](../../frontend/tests/ink-pad.spec.ts) | H 处理续写。学习体验第五、六批覆盖套索、纸色与画布范围。P3.2 免证书连接仍暂缓 |
| [手稿融入笔记本](ink-notebook-integration-v1.md) | §13–15 记录 N1–N3e，含回收站、关联、推送切换、命名快照、搜索和[关闭保护](../../frontend/src/ink/close-guard.ts) | H、R6b、R8 回归。学习体验第四批补对话摘录与回链，独立于本人回执 |
| [手稿对齐与外部材料](ink-feynman-alignment-and-external-ingest-v0.1.md) | #109–111 导入，#112–117 手稿暂存、平板提交及工作区小π，四姿态已接通 | C 复用。红笔叠层、留白底图和同源 JSON 暂存研究池 |
| [Sage、Scene 与 Sketch](sage-probe-and-interactive-scene-v0.1.md) | Slice 1、2a/2b 与 §9 首轮图解 #119 已合入，见[场景测试](../../frontend/tests/app-scene-tools.spec.ts) | R8 检查可用与缺依赖两种路径。2D 图、影片联动、离线帧、出版导出后续评估 |

## 基础能力与历史设计

| 提案 | 核对入口与实施边界 | 去向 |
| --- | --- | --- |
| [核心工作流](core-workflow-design.md) | 探索稿，现行实现见[沙箱和工作区对话](../sandbox-flow.md) | F 继承用户意图，不把整份设想加入首发 |
| [模型与基础设施](core-workflow-foundations-extension-v0.1.md) | §4.5 证明局部纠偏仍缺正式写入，手稿与学习记录已有独立提案 | E2 继承证明路线。长期规划与自动编排另评 |
| [来源发现审核总览](discovery-review-roadmap-v1.md) | 下列四项的历史总纲 | R8 复跑共同验收场景，避免重复排期 |
| [发现记录与恢复](discovery-run-recovery-v1.md) | [台账](../../frontend/src/discovery/discovery-ledger.ts)及[恢复测试](../../frontend/tests/discovery-restore.spec.ts) | R7/R8 恢复原结果与决定 |
| [发现审核工作区](discovery-review-workspace-v1.md) | [审核页](../../frontend/src/review/workspace.ts)和[局部图](../../frontend/src/review/review-graph.ts)已接通 | R8 核对来源，不与 R4 的暂存条目编辑混淆 |
| [Markdown 到 PDF 回链](markdown-pdf-backlink-v1.md) | [映射](../../crates/mathscape-orchestrator/src/markdown_pdf_map.rs)与[阅读器](../../frontend/src/reader/backlink.ts)已有实现 | R8 检查页、区域定位与无法精确定位时的降级 |
| [撤回来源登记](discovery-registration-reversal-v1.md) | 已实现撤回、重新登记及恢复未登记审核，见[登记工作区](../../frontend/src/discovery/registration-workspace.ts) | R8 核验共享保护。通用撤销不在此范围 |
| [Markdown 修订](markdown-patch-v1.md) | [显式修订](../../apps/mathscape-desktop/src/markdown_patch.rs)保留原产物，自动 A→P→B 编排仍是后续项 | R7/R8 保留修订和定位，暂缓新编排 |
| [用户地图更新](user-map-update-v1.md) | [检查器编辑](../../frontend/src/map-edit/inspector-edit.ts)与[影响预览](../../frontend/src/map-edit/impact-preview.ts)用于已入图对象 | R4 另做接受前修改，R8 复核旧 revision |
| [前端整改](frontend-code-refactor.md) | 已有[类型事件](../../frontend/src/core/events.ts)、控制器与 Vitest 测试。F4 仍暂缓 | 随涉及模块做必要调整，保留旧稿阶段编号 |
