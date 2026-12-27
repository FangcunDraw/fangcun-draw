# E98 统一模态对话框模板模型（Issue #315）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e98-dialog-model`
- 实现：`apps/tracedraw/src/dialog_model.rs`（纯逻辑，不依赖界面、文件系统、环境、进程、时钟、线程或网络，wasm32 安全）
- 规格来源：Issue #315「统一模态对话框模板」与任务书

## 范围与边界

本模块是确认对话框（含危险确认）与文本输入对话框共用的模板模型。它只回答「用户做某事时发生什么」，
不绘制、不开窗、不带语言包：标题栏与图标、正文、固定的主/次按钮顺序、Esc 与 Enter 语义、初始焦点位于安全按钮、
背景遮罩点击行为、窄窗口下的有界滚动，全部由本模型确定。

- 纯逻辑：不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、网络或线程。
- 非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不对用户数据做裸索引（只用 `get`/迭代器）。
- 不回显输入：标题与正文按字符边界截断到上限；错误为固定英文文案，绝不重复调用方传入的值。
- 不修改 `ui/theme.rs`，也不修改任何现有对话框；本 PR 只新增本模块、`lib.rs` 一行 `mod` 声明与本说明。

## 模板表

`DialogKind` 有三种，各带稳定 `id()` 与 `ALL`；按钮模板一律为「主按钮在前、次按钮在后」的两个按钮
（恰好一个 `Primary` 与一个 `Secondary`），初始焦点始终是安全按钮 `Secondary`，绝不是危险主按钮。

| 种类 | `id()` | 按钮顺序 | 初始焦点 | 主按钮是否危险 | 遮罩点击 |
|---|---|---|---|---|---|
| `Confirm` | `confirm` | `Primary`, `Secondary` | `Secondary` | 否 | 关闭（`Cancel`） |
| `DestructiveConfirm` | `destructive_confirm` | `Primary`, `Secondary` | `Secondary` | 是（`is_danger(Primary)` 为真） | 忽略（`None`） |
| `TextInput` | `text_input` | `Primary`, `Secondary` | `Secondary` | 否 | 关闭（`Cancel`） |

`DialogButton` 取值 `Primary`、`Secondary`、`Cancel`，各带稳定 `code()`（`primary`、`secondary`、`cancel`）。
`Cancel` 是 Esc 与非危险对话框遮罩点击落到的那枚「放弃」令牌；模板本身只放主、次两枚按钮。

`DialogIcon` 取值 `None`、`Info`、`Question`、`Warning`、`Danger`，各带稳定 `id()`。
三种种类的默认图标分别为 `Question`、`Danger`、`Question`，可用 `with_icon` 覆盖。

## Esc / Enter / 遮罩语义

- `escape_result()`：任何种类都返回 `DialogButton::Cancel`，即关闭对话框。Esc 永不触发主操作，因此即便是危险确认也可安全退出。
- `enter_result(focused)`：返回 `focused` 本身，前提是它是模板按钮；若不在模板内（例如 `Cancel`），回退到初始焦点（安全按钮）。
  由此「初始焦点在安全按钮 + Enter 触发焦点按钮」意味着刚打开时按 Enter 做的是安全动作。
- `mask_click_result()`：非危险对话框返回 `Some(Cancel)`（关闭）；危险对话框返回 `None`（忽略），用户必须显式选择按钮。
- `focus_next(current)` / `focus_prev(current)`：在模板按钮间前后循环；`current` 不在模板内时，前进落到第一枚、后退落到最后一枚。
- `body_scroll(lines)` / `body_is_scrollable(lines)`：见下节滚动边界。

## 输入校验

`TextInputSpec` 描述一个文本输入：`label`、`initial`、`max_chars`、`allow_empty`、可选的 `required_pattern`。
构造即满足上限：`max_chars` 被夹到 `MAX_INPUT_CHARS`，`label` 截到 `MAX_TITLE_CHARS`，`initial` 截到 `max_chars`，
均在字符边界处截断。`required_pattern` 由 `with_required_pattern` 设置。

`DialogModel::validate_input(&str)` 的检查顺序固定，返回 `Result<(), DialogError>`：

1. 非文本输入 → `NotTextInput`。
2. 含控制字符（`char::is_control`）→ `InputHasControlChars`。
3. 字符数超过 `max_chars` → `InputTooLong`。
4. 空串且不允许空 → `InputEmpty`。
5. 设了必需模式且不满足 → `PatternHintUnmet`。

`PatternHint` 是确定性的模式提示占位，取值 `NoWhitespace`、`Alphanumeric`、`DigitsOnly`、`LettersOnly`，
各带 `id()`、`hint()`（英文占位提示，如「digits only」）与 `matches(&str)`。空串对任何模式都「空真」成立，
是否允许空由 `allow_empty` 单独决定。模式不依赖正则库。

## 滚动边界

`MAX_VISIBLE_BODY_LINES`（默认 12）限定一次可见的正文行数。`body_scroll(total_lines)` 返回 `BodyScroll`：

- `visible_lines()` = `min(total_lines, MAX_VISIBLE_BODY_LINES)`。
- `is_scrollable()` = `total_lines > visible_lines()`，与 `body_is_scrollable(total_lines)` 一致。
- `max_first_line()` = `total_lines - visible_lines`（饱和减）。
- `window(first_line)`：`first_line` 夹到 `max_first_line()`，返回 `BodyWindow`（`first`、`end` 为左闭右开、`len`、`is_empty`），
  因此过期或过大的偏移也总落在正文内，`usize::MAX` 不溢出。

## 有界常量

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_TITLE_CHARS` | `80` | 标题字符上限，也用于输入框标签 |
| `MAX_BODY_CHARS` | `2000` | 正文字符上限 |
| `MAX_INPUT_CHARS` | `1024` | 输入初值与被校验值的字符上限，`max_chars` 也夹到此值 |
| `MAX_VISIBLE_BODY_LINES` | `12` | 一次可见的正文行数上限 |

## 接口

| 项 | 说明 |
|---|---|
| `DialogKind` | `Confirm`、`DestructiveConfirm`、`TextInput`；`ALL`、`id()`、`from_id()`、`buttons()`、`safe_button()`、`is_destructive()`、`is_text_input()`、`default_icon()` |
| `DialogButton` | `Primary`、`Secondary`、`Cancel`；`ALL`、`code()`、`from_code()`、`is_primary()` |
| `DialogIcon` | `None`、`Info`、`Question`、`Warning`、`Danger`；`ALL`、`id()`、`from_id()` |
| `PatternHint` | `NoWhitespace`、`Alphanumeric`、`DigitsOnly`、`LettersOnly`；`ALL`、`id()`、`hint()`、`matches()` |
| `TextInputSpec` | `new()`、`with_required_pattern()`、`label()`、`initial_text()`、`max_chars()`、`allow_empty()`、`required_pattern()`、`pattern_hint()` |
| `BodyWindow` | `first()`、`end()`、`len()`、`is_empty()` |
| `BodyScroll` | `total_lines()`、`visible_lines()`、`is_scrollable()`、`max_first_line()`、`window()` |
| `DialogModel` | `confirm()`、`destructive_confirm()`、`text_input()`、`with_icon()`、`kind()`、`title()`、`body()`、`icon()`、`buttons()`、`initial_focus()`、`input()`、`is_danger()`、`escape_result()`、`enter_result()`、`mask_click_result()`、`focus_next()`、`focus_prev()`、`body_scroll()`、`body_is_scrollable()`、`validate_input()` |
| `DialogError` | 校验拒绝；`code()`、英文 `Display`、`std::error::Error` |

## 错误码

`DialogError` 的稳定短码与英文说明（固定文本，不回显输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `InputTooLong` | `input_too_long` | `input exceeds the maximum length` |
| `InputHasControlChars` | `input_has_control_chars` | `input contains control characters` |
| `InputEmpty` | `input_is_empty` | `input is empty but a value is required` |
| `PatternHintUnmet` | `pattern_hint_unmet` | `input does not match the required pattern` |
| `NotTextInput` | `not_text_input` | `the dialog has no text input to validate` |

## 测试

`dialog_model::tests` 共 18 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `kind_ids_and_all` | 三种 `id()`、`ALL` 长度、`from_id` 往返、未知 id 返回 `None` |
| `icon_ids_and_unknown` | 五种图标 `id()` 往返、未知 id |
| `button_codes_and_unknown` | 三种按钮 `code()` 往返、`from_code` 未知码、`is_primary` |
| `pattern_ids_and_hints` | 四种模式 `id()` 与 `hint()` 非空 |
| `buttons_and_focus_for_all_kinds` | 各类按钮恰一主一次、固定顺序、初始焦点为 `Secondary`、危险仅危险确认的主按钮 |
| `title_and_body_are_bounded` | 标题/正文按字符上限截断，含中文不切半字 |
| `initial_text_is_bounded_and_icon_can_change` | 初值截到 `max_chars`、`with_icon` 覆盖 |
| `escape_result_per_kind` | 各类 Esc 均为 `Cancel` |
| `enter_result_activates_focused_or_falls_back` | Enter 触发焦点按钮；焦点为 `Cancel` 时回退安全按钮 |
| `mask_click_per_kind` | 非危险关闭、危险忽略 |
| `focus_cycling_wraps` | 前进/后退循环、越界起点的落点 |
| `validate_input_cases` | 正常、空、超长、控制字符、允许空 |
| `validate_pattern_hint` | 模式匹配与拒绝、`pattern_hint()` 占位提示 |
| `validate_rejects_non_text_input` | 确认框校验返回 `NotTextInput` |
| `body_scroll_boundaries` | 0 行、短正文、恰好上限、超上限、过期偏移夹取 |
| `error_codes_are_unique_and_non_empty` | 五个错误码唯一且非空 |
| `error_display_and_trait_object` | `Display` 文案与作为 `std::error::Error` |
| `extreme_input_never_panics` | 空标题正文、`usize::MAX` 上限夹取、零宽输入、`usize::MAX` 行数不溢出 |

## 集成计划

本 PR 为纯逻辑模板，不改现有对话框。后续接入分两步：

1. 危险确认迁移：把现有删除类确认（如预设删除 #1816，以及 `ui/dialogs.rs` 里的各类 `Confirm*`）的按钮、
   Esc/Enter、遮罩行为改由 `DialogModel::destructive_confirm` 提供，危险主按钮由 `is_danger` 决定样式。
2. 重命名与输入迁移：把带名称输入框的对话框（`RenamePage`、`RenameLayer`、`RenameObject` 等）改由
   `DialogModel::text_input` 构建，输入校验走 `validate_input`，占位提示取 `PatternHint::hint`。

接入阶段的界面文案（预计约 24 个键，覆盖确认、删除确认、重命名与输入等界面）必须经 i18n 表，
不在本模块硬编码，也不在本 PR 内完成。本模块自身不含任何界面字符串，仅 `PatternHint::hint` 提供英文占位提示，
翻译时改由 i18n 提供。

## CI 说明

- 目标工具链为固定版本 `1.97.0`，`cargo clippy --workspace` 以 `-D warnings` 运行；本模块只依赖 `std`，edition 2021。
- 测试命令：`cargo test -p tracedraw --lib dialog_model`。
- 模块顶部 `#![allow(dead_code)]`，因为接入前部分访问器暂无调用方。

## 回退

撤销本 PR 的合并提交即可。本改动为纯新增（一个模块、`lib.rs` 一行声明、一份说明），不涉及配置迁移、数据清理或界面行为变化，回退无副作用。
