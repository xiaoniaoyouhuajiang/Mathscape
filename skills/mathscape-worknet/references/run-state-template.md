# worknet_run：可恢复的工作状态模板

每次构图都应有一个可恢复的 run。它可以是 Markdown，也可以是 JSON；关键是字段含义稳定。

```yaml
schema_version: worknet_run v0
run_id: "…"
object_ref: "…"
user_goal: "用一句话写本轮想理解或验证什么"
current_stage: S1
source_scope: []
branch_ids: []
route_ids: []
capabilities: {}
reference_reads: []
user_questions: []
staged_artifacts: []
change_set_id: null
checks:
  I1: pending
  I2: pending
  I3: not_applicable
  I4: pending
  I5: pending
  I6: pending
  I7: pending
blocked_reasons: []
open_debts: []
next_action: "…"
```

状态含义：

- `pending`：还没有做检查；
- `pass` / `fail`：已经做了检查并保留理由；
- `not_applicable`：条款确实不适用，必须写理由；
- `undecidable_under_current_criteria`：当前准则无法判断，不能当作 pass；
- `blocked`：缺少能力、用户回答或必要证据，暂时不能推进。

`current_stage` 只表示下一步工作位置，不表示数学正确。重启或新 round 时先读这个文件，再查工作区现状和 staged 记录。

## 可选：PDF 教材导航记录

在 PDF 教材里导航过（见 `pdf-navigation-guide.md`）时，可以在 run 里加一个 `pdf_navigation` 块，避免同一会话里重复翻页：

```yaml
pdf_navigation:
  - artifact_id: "mathscape:artifact/…"
    outline_source: embedded   # embedded | visual_toc | sampled
    toc_pdf_pages: []          # 印刷目录所在的 PDF 页序（从 1 开始）
    offsets:                   # pdf_page = printed_page + k，只在给出的印刷页区间内有效
      - printed: [1, 120]
        k: 1
        verified_at_pdf_pages: [9, 11]
    sections:
      - title: "形式幂级数及其运算"
        pdf_page: 9
        verified: true
```

- 页序一律从 1 开始；电子书签的条目按 `pdf_page_index + 1` 换算后再记，不要再叠加印刷偏移。
- 只记已经看过的依据。没核对过的章节写 `verified: false`，远距离跳转后先核对。
- 这些记录只服务导航，不写入地图，也不能作为引用依据。run 在会话 scratch 里，开新会话后需要重新导航。
