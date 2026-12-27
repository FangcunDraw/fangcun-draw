# E15 方寸助手分区折叠与状态徽标（GitHub Issue #185）

分支：`feat/e15-assistant-sections`（基于最新 `origin/main` 8f890e4）
范围：`apps/tracedraw/src/assistant/sections.rs`（新增）、`assistant/mod.rs`、`assistant/panel_input.rs`、`ui/assistant_docker.rs`、`ui/assistant_docker/history.rs`、24 个语言包新增 `assistant.badge_*` 段、本文件。

## 目标

把方寸助手面板的各区块整理为可折叠分区，在标题上显示该区块的关键状态徽标；折叠状态在会话内保持；窄窗口下徽标缩短而不是把操作按钮挤出面板。#257 的卡片化视觉保留：每个分区仍然是一张圆角卡片，标题是卡片里的第一行。

## 分区清单

面板从上到下分成十个可折叠分区，另有英雄头部、提醒条和离线指令面板保持原样：

| 分区 | `SectionId` | 标题语言键 | 徽标内容 | 默认状态 |
| --- | --- | --- | --- | --- |
| 指令 | `Instruction` | `assistant.input_section` | 面板状态（待确认 / 预览过期 / 预览对象数 / 选中数） | 展开 |
| 快捷预设 | `Presets` | `preset.section` | 预设总数（内置 + 已保存） | 展开 |
| 所选对象 | `Selection` | `assistant.objects` | 选中数量 | 展开 |
| 可编辑性检查 | `Guard` | `assistant.guard_section` | 阻断对象数；无阻断时为「就绪」 | 折叠 |
| 精确移动 | `Move` | `assistant.move_section` | 就绪 / 暂无 | 展开 |
| 指令预览 | `Sequence` | `assistant.sequence_section` | 预览步骤的对象数；过期时为「已过期」 | 展开；仅在有预览时出现 |
| 隔离预览 | `Preview` | `assistant.preview_section` | 预览对象数；过期时为「已过期」 | 展开 |
| 另存校样 | `Proof` | `assistant.proof_section` | 就绪 / 暂无 | 折叠 |
| 最近操作 | `History` | `assistant.history_section` | 可撤销的操作条数 | 折叠 |
| 连接管理 | `Connections` | `conn.title` | 已配置 / 总数；检测中显示「检测中」 | 折叠 |

「指令预览」分区只在有预览时出现（`app.assistant_sequence.is_some()`），与改动前该区块在无预览时整块不画的行为一致。

## 折叠状态的存放

折叠状态存在 `assistant/panel_input.rs` 的 `PanelState` 里：

```rust
pub folded_sections: crate::assistant::sections::FoldState,
```

`FoldState`（`assistant/sections.rs`）持有 `Vec<SectionId>`，即被折叠的分区名字列表。它：

- 不存在任何全局静态变量里，程序重启后回到默认状态；
- 随 `App` 存活，因此切换页面、关闭面板、重新打开面板（甚至切换到别的文档再回来）都保持折叠；
- 用 `SectionId` 枚举而不是字符串键或裸索引，所以新增分区不会改变已有分区的含义；
- `PanelState` 新增 `is_folded(section)` 与 `toggle_section(section)` 两个方法给界面用。

界面侧的折叠由 `ui/assistant_docker.rs` 的 `section()` 统一处理：它在卡片里画一行标题（强调色竖条 + 标题 + 徽标 + 折叠箭头），整行可点击，点击即 `toggle_section`。折叠后分区内容不绘制，标题行仍在，所以任何分区都能再次展开。

## 徽标来源

徽标的数值全部来自实时状态，不写死。`ui/assistant_docker.rs` 的 `badge_state(app)` 在每帧开始时读一次应用状态，构造 `BadgeState`；`assistant/sections.rs` 的 `badge_for(section, state)` 根据分区算出 `Badge { text, tone, description }`。同一帧里所有分区读的是同一份状态，所以两个徽标不可能互相矛盾。

各字段的数据来源：

| `BadgeState` 字段 | 来源 | 用于 |
| --- | --- | --- |
| `selected` | `app.selection.len()` | 所选对象、指令、精确移动 |
| `blocked` | `guard::check_app(...).blocked_count()` | 可编辑性检查 |
| `ready` | `guard::check_app(...).can_apply()` | 可编辑性检查、精确移动 |
| `preview_count` / `preview_ready` / `preview_stale` | `app.assistant_sequence` / `app.assistant_preview` 的 `is_valid()` 与 `len()` | 指令、指令预览、隔离预览 |
| `needs_clarification` | `app.assistant_panel.clarification.is_some()` | 指令 |
| `presets` | `presets::BUILTINS.len() + app.settings.assistant_presets.len()` | 快捷预设 |
| `history` | `assistant::history::recent(app).count()` | 最近操作 |
| `can_save_proof` | `app.drawing_shown() && !app.doc().pages.is_empty()` | 另存校样 |
| `connections_ready` / `connections_total` / `connections_busy` | `app.settings.connections` 各通道的 `key_ref_supported` + `validate()`，以及 `app.assistant_capabilities.busy()` | 连接管理 |

徽标视觉复用面板已有语言：`dot()` 的彩色圆点、`with_alpha()` 的半透明底色、`Tokens::ACCENT`（正常）、`ui.visuals().warn_fg_color`（需要注意）、`Tokens::text_dim()`（无内容）。没有引入新的配色体系。徽标悬停时给出 `徽标语气: 说明` 的完整句子，供屏幕阅读器使用。

## 窄窗口不溢出

标题行的宽度在绘制前就算好：

- `HEADER_CHROME`（强调条 + 箭头 + 间距）先从可用宽度里扣掉；
- 标题最多拿走剩余宽度的 55%，剩下的给徽标；
- 徽标文字用 `painter().layout_no_wrap()` 量出实际宽度，超出可用宽度时由 `shorten()` 逐字符裁到能放下为止（下限 12 px），再交给 `egui::Label::truncate()` 兜底；
- 箭头最后画，永远不会被挤出面板。

因此在 200 px 宽的面板里徽标会变短，而标题、箭头和分区里的操作按钮都不会被截断。

## 语言包

24 个语言包各新增 19 个 `assistant.badge_*` 键，位置在 `assistant.guard_ready_count` 之后（`assistant.` 段内、已有 assistant 键附近），只插入新行，不重排文件其余内容：

- `assistant.badge_ok` / `badge_none` / `badge_stale` / `badge_busy` / `badge_attention`：徽标上显示的短值；
- `assistant.badge_tone_good` / `badge_tone_idle` / `badge_tone_warn`：徽标语气的名字（悬停提示用）；
- `assistant.badge_selected_desc` / `badge_blocked_desc` / `badge_preview_desc` / `badge_presets_desc` / `badge_history_desc` / `badge_connections_desc`：带数量的说明；
- `assistant.badge_ready_desc` / `badge_none_desc` / `badge_stale_desc` / `badge_busy_desc` / `badge_attention_desc`：不带数量的说明。

`zh-CN` 与 `zh-TW` 用中文，其余 22 个语言包用英文（沿用本仓库对小语种的既有做法）。

## 测试

新增测试（`assistant/sections.rs` 的 `mod tests`，17 个）：

- `the_fold_state_starts_empty_and_keeps_every_choice`：折叠与展开互为逆操作。
- `folding_twice_folds_a_section_only_once`：同一分区不会被记录两次。
- `the_defaults_fold_the_rarely_used_blocks`：默认展开指令与精确移动，默认折叠检查、校样与连接。
- `the_defaults_keep_the_users_choices_of_other_sections`：用户展开的分区不会被默认状态改回。
- `folding_every_section_and_unfolding_it_again_works`：全折叠与全展开。
- `the_selection_badge_counts_the_selected_objects` / `the_selection_badge_warns_without_a_selection`：选中数量与语气。
- `the_guard_badge_counts_the_blocked_objects` / `the_guard_badge_is_good_without_a_blocker`：阻断数与就绪徽标。
- `the_preview_badge_warns_when_the_preview_is_stale` / `the_preview_badge_counts_the_objects_it_would_move`：预览有效性与对象数。
- `the_connections_badge_shows_the_ready_channels` / `the_connections_badge_is_good_when_every_channel_is_ready` / `the_connections_badge_says_busy_while_a_check_runs`：连接就绪数与检测中。
- `the_instruction_badge_warns_when_a_choice_is_needed`：需要澄清时提示。
- `every_section_has_a_badge_and_a_title`：每个分区都有非空的徽标文本、说明和标题。
- `the_badge_of_a_section_follows_the_state_it_reads`：徽标值随传入的状态变化。

新增渲染测试（`ui/assistant_docker.rs` 的 `mod render_tests`，6 个）：

- `a_folded_section_hides_its_block_and_keeps_the_fold`：折叠后分区内容不画、标题仍在；展开后内容回来；折叠状态存在面板上。
- `every_section_keeps_its_heading_when_it_is_folded`：全部折叠后每个分区标题仍可见。
- `the_selection_badge_follows_the_selection`：选中徽标从 0 变成 1。
- `the_guard_badge_counts_the_blocked_objects`：锁定对象后徽标变成 1。
- `the_preview_badge_counts_the_objects_it_would_move`：提交指令后预览徽标显示对象数。
- `a_narrow_panel_does_not_push_the_buttons_out`：200 px 宽面板里提交按钮和分区标题都还在。

已有测试未删除、未修改。

## 验证命令与实际结果

本机未安装 Rust 工具链（`cargo` / `rustc` 均不存在），未在本地运行 `cargo test` / `cargo clippy` / wasm 构建。按项目约定以云端 CI 为准，本节只列出本地确实跑过的检查。

本地已执行的静态检查：

- `python3 scripts/ci/check_lang_keys.py`：通过，24 个语言包全部 `OK`，输出 `OK: no new problem.`（`uk.toml` 的 3 条 baseline warning 为既有问题，与本次改动无关）。
- `git diff --check`：通过（见下）。
- 24 个语言包各新增 19 行（`git diff --stat -- apps/tracedraw/lang`：24 files changed, 456 insertions(+)），无其它行改动。
- 人工核对：非测试代码未使用 `unwrap` / `expect` / `panic!` / `todo!`；未使用裸的文件索引；界面文件未改动文档数据，界面只读状态并调用既有命令。

云端待验证（PR 检查）：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、`merged-work`、网页版构建。

## 未验证项

- 桌面与网页版实机点击截图：待云端构建后补充分区折叠与徽标的截图。
- 徽标悬停提示的实际排版宽度：逻辑已由单元测试覆盖，悬停气泡本身未在实机点选。
- 折叠箭头与徽标在极窄面板（小于 150 px）下的观感：逻辑已保证按钮不被挤出，极窄下的观感待实机确认。
- 21 个小语种的语言措辞（沿用英文源文本）。
- Rust 编译与测试：本机无工具链，未本地运行，待云端 CI 验证。

## 回退方法

回退本分支的提交即可恢复原状：删除 `assistant/sections.rs`、`assistant/mod.rs` 的模块声明、`panel_input.rs` 的 `folded_sections` 字段与两个方法、`assistant_docker.rs` 的 `badge_state` / `section` / `collapsible_header` / `badge_chip` / `shorten` / `paint_chevron` / `badge_ink` 与各分区调用、24 个语言包的 `assistant.badge_*` 段、本文件。折叠状态只存在于内存中，回退后不影响文档、设置与历史。

## 分工说明

E15（#185）由 Qoder 负责，分支 `feat/e15-assistant-sections`。未推送远端，未创建 PR，未合并任何分支。改动只涉及 `assistant/` 与 `ui/assistant_docker.rs`，未触碰并行开发中的 AI 生图面板（`ai_image.rs`、`ai_image_result.rs`、`ui/ai_generate_docker.rs`）。
