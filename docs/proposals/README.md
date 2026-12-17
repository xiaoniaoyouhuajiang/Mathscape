# 设计提案与状态索引

提案记录设计背景和候选方案，不等同于已实施的功能。工程现状以[架构](../architecture.md)、主文档与代码为准。

状态摘自各文档的状态行；没有状态行的标为「未标注」。日期为迁移前 Git 历史中的最后修改日期。

| 文件 | 主题 | 状态 | 最后修改（迁移前） |
| --- | --- | --- | --- |
| [core-workflow-design.md](core-workflow-design.md) | 核心工作流与 Agent 执行层 | 探索草案 | 2026-10-17 |
| [core-workflow-foundations-extension-v0.1.md](core-workflow-foundations-extension-v0.1.md) | 核心工作流的模型与基础设施 | 讨论草案 | 2026-10-17 |
| [discovery-registration-reversal-v1.md](discovery-registration-reversal-v1.md) | 来源登记撤回与重新登记 | 已实现 | 2026-10-08 |
| [discovery-review-roadmap-v1.md](discovery-review-roadmap-v1.md) | 内容发现审核与回链路线图 | 未标注 | 2026-10-08 |
| [discovery-review-workspace-v1.md](discovery-review-workspace-v1.md) | 内容发现审核工作区 | 未标注 | 2026-09-26 |
| [discovery-run-recovery-v1.md](discovery-run-recovery-v1.md) | 发现运行台账与结果恢复 | 未标注 | 2026-10-08 |
| [expansion-action-charter-draft-v0.1.md](expansion-action-charter-draft-v0.1.md) | Agent–用户协作与扩图行动纲领预案：双层分工、扩图阀门、意图原型与校准清单 | 预案草案（暂不写入 Skill，待 Slice G 真实案例验证） | 2026-12-15 |
| [frontend-code-refactor.md](frontend-code-refactor.md) | 前端架构稳定化整改 | Approved（整改阶段） | 2026-09-29 |
| [handwriting-input-infrastructure-v1.md](handwriting-input-infrastructure-v1.md) | 手写输入基础设施 | P0/P0.1 至 P3.1（含 P3.1.1）已实现并经用户回归确认；P3.2 暂缓 | 2026-10-17 |
| [inquiry-anchored-learning-map-v0.1.md](inquiry-anchored-learning-map-v0.1.md) | 以问题为锚的学习地图：问题对象、学习模式、演绎回执与细粒度审核 | 提案草案（切片 1–4 已实现；2026-12-17 修订 §2.4 问题演化与两层子问题语义） | 2026-12-17 |
| [inquiry-curation-v0.1.md](inquiry-curation-v0.1.md) | 以问题为起点的取材：取材请求、取材线程与按原字节入库 | 已实现首版（含 §9 取材区修订） | 2026-12-11 |
| [inquiry-curation-v0.2.md](inquiry-curation-v0.2.md) | 以问题为锚的资料工作台与理解档案：结构化 `INDEX.md`、路径与正文保真、本地目录只读挂载与长期回溯 | Slice E + F 已合入；Slice G 已实现并完成桌面回归 | 2026-12-16 |
| [ink-feynman-alignment-and-external-ingest-v0.1.md](ink-feynman-alignment-and-external-ingest-v0.1.md) | 手稿驱动费曼演绎对齐工作流与外部材料摄取 | 开发提案草案（模块四初版已落地；小π跨端连续闭环与对话解耦已修订） | 2026-12-05 |
| [ink-notebook-integration-v1.md](ink-notebook-integration-v1.md) | 手稿融入数学笔记本 | 开发提案草案 | 2026-10-27 |
| [markdown-patch-v1.md](markdown-patch-v1.md) | 内容发现中的 Markdown 校对 | 未标注 | 2026-10-07 |
| [markdown-pdf-backlink-v1.md](markdown-pdf-backlink-v1.md) | Markdown 到 PDF 精确回链 | 未标注 | 2026-10-07 |
| [sage-probe-and-interactive-scene-v0.1.md](sage-probe-and-interactive-scene-v0.1.md) | SageMath 计算探针与声明式交互数学场景 | Slice 1 & 2a/2b 已合入主干；§9 工程交互图解 `sketch.propose`（方案 A）与姿态引导修复已实现待回归 | 2026-12-12 |
| [user-map-update-v1.md](user-map-update-v1.md) | 用户侧地图更新 | 未标注 | 2026-09-23 |
