# E54 右侧面板标签栏（Issue #271）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e54-panel-tabs`
- 实现：`apps/tracedraw/src/panel_tabs.rs`（纯逻辑，不依赖界面、语言包、文件系统、环境变量、时钟、线程或网络，wasm32 可编译）
- 规格来源：Issue #271「右侧面板标签栏」与任务书

## 范围与边界

右侧面板区把多个面板（属性、图层等）排成一行标签，本模块只承载这一行背后的规则：
标签定义、当前选中与切换、标签超过宽度时的溢出菜单、能否关闭与固定，以及
Left / Right / Enter / Esc 的键盘状态机。此处不含任何绘制代码，宿主负责渲染标签、
画溢出按钮并读取各方法返回的有界结果，因此桌面版与浏览器版共用同一份逻辑，也能单独测试。

- 纯逻辑：不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、网络与线程。
- 非测试代码没有 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不对数据做裸索引。
- 代码与注释为英文，全文没有 em dash。
- 不回显调用方输入：标题在建立规格时就被校验与限定，错误只带固定英文说明。
- 不修改 `ui/theme.rs`，不接入任何面板；本模块为独立的草稿逻辑。

## 标签定义与边界

`TabId` 是标签在一条栏内的稳定标识，值对模块不透明，只做相等比较，`raw()` 取原值。

`TabSpec { id, title, closable, pinnable }` 是一条标签的固定定义，字段私有，只能经
`TabSpec::new(id, title, closable, pinnable)` 建立，因此不变式恒成立：

- **标题去空白**：先 `trim` 去掉首尾空白，再去空白后为空返回 `TitleEmpty`。
- **控制字符**：去空白后仍含控制字符（如制表符、换行）返回 `TitleControlChar`。
- **长度上限**：超过 `MAX_TITLE_CHARS` 返回 `TitleTooLong`，超长一律拒绝，绝不静默截断。
- **存储**：通过的标题按去空白后的文本保存；访问器 `id()`、`title()`、`closable()`、`pinnable()`。

`TabBar::new(tabs)` 建立标签栏并默认选中第一个标签，校验：

- 标签集合为空返回 `EmptyTabs`。
- 标签数超过 `MAX_TABS` 返回 `TooManyTabs`。
- 两条标签 id 相同返回 `DuplicateId`。

有界常量：

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_TABS` | `12` | 一条栏最多容纳的标签数 |
| `MAX_TITLE_CHARS` | `40` | 标题允许的最多字符数，超出被拒 |

## 溢出规则

`visible_count(width_px, tab_width_px, overflow_button_px) -> VisibleTabs { visible, overflow }`
计算能显示多少标签、是否需要溢出按钮，结果确定且永不为负：

- 若全部标签的宽度（`标签数 * tab_width_px`）不超过 `width_px`，则全部显示、无溢出按钮。
- 否则需要溢出按钮：先在宽度中为 `overflow_button_px` 预留位置，剩余宽度 `width_px - overflow_button_px`
  再除以 `tab_width_px` 得到可显示的标签数，其余进入溢出菜单。
- `tab_width_px` 为 0 时视为全部显示；`width_px` 为 0 且标签宽度非 0 时视为一个都放不下、
  显示溢出按钮。减法用饱和运算，除法前已保证除数非 0，因此不会 panic 也不会出现负数。

`overflow_tabs(...) -> Vec<TabId>` 返回未显示、进入溢出菜单的标签 id，按栏内原始顺序排列；
全部放得下时返回空表。

## 关闭与固定规则

`close(id)` 的拒绝顺序固定且确定，任一拒绝都让标签栏保持原样：

1. 未知 id 返回 `UnknownTab`。
2. 仅剩一个标签返回 `LastTab`（最后一个标签不能关闭）。
3. 已固定的标签返回 `PinnedTab`。
4. 标记为不可关闭的标签返回 `NotClosable`。

成功关闭后，选中位置仍落在合法标签上：被关标签在选中之前则选中前移一位，
被关的正是当前选中则回退到末尾可用标签。

`set_pinned(id, pinned)`：未知 id 返回 `UnknownTab`；对不可固定的标签尝试固定返回
`NotPinnable`；取消固定始终允许。`is_pinned(id)` 返回 `Option<bool>`。

## 键盘状态机

`keyboard(key, visible)` 中 `visible` 由 `visible_count(...).visible` 传入，并夹到标签总数。
Left / Right 只在可见标签之间移动并首尾环绕；当选中标签不在可见范围内时，
Right 跳到第一个可见标签、Left 跳到最后一个可见标签。

| 按键 | 行为 | 返回 |
|---|---|---|
| `Left` | 选中前移到上一个可见标签，在开头环绕到最后一个 | `Selection(新选中 id)` |
| `Right` | 选中后移到下一个可见标签，在末尾环绕到第一个 | `Selection(新选中 id)` |
| `Enter` | 激活当前选中的标签 | `Activated(当前选中 id)` |
| `Esc` | 关闭溢出菜单，焦点交回父级 | `Dismissed` |

没有可见标签时，Left / Right 不做任何改动，返回 `Ignored`。`Enter` 与 `Esc` 不受可见数影响。

溢出菜单的开关另有 `overflow_open()`、`set_overflow_open(bool)`、`open_overflow()`；
`Esc` 会把它置为关闭并返回焦点信号。

## 接口

| 项 | 说明 |
|---|---|
| `MAX_TABS` / `MAX_TITLE_CHARS` | 标签数上限 `12` 与标题字符上限 `40` |
| `TabId` | 标签 id；`new(raw)`、`raw()` |
| `TabSpec` | 标签定义；`new(id, title, closable, pinnable)`、`id()`、`title()`、`closable()`、`pinnable()` |
| `VisibleTabs` | 溢出计算结果；公开字段 `visible: usize`、`overflow: bool` |
| `TabKey` | 按键枚举；`Left`、`Right`、`Enter`、`Esc` |
| `KeyboardOutcome` | 键盘结果；`Selection(TabId)`、`Activated(TabId)`、`Dismissed`、`Ignored` |
| `TabBar` | 标签栏本体；`new`、`tab_count`、`ids`、`tab`、`selected`、`select`、`is_pinned`、`set_pinned`、`close`、`visible_count`、`overflow_tabs`、`overflow_open`、`set_overflow_open`、`open_overflow`、`keyboard` |
| `TabError` | 各类拒绝原因；`code()`、英文 `Display`、`std::error::Error` |

## 错误码

`TabError` 的稳定短码与英文说明（固定文本，不回显任何输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `EmptyTabs` | `empty_tabs` | `no tabs were given` |
| `TooManyTabs` | `too_many_tabs` | `too many tabs for the bar` |
| `DuplicateId` | `duplicate_id` | `two tabs share the same id` |
| `TitleEmpty` | `title_empty` | `a tab title is empty` |
| `TitleTooLong` | `title_too_long` | `a tab title is too long` |
| `TitleControlChar` | `title_control_char` | `a tab title contains a control character` |
| `UnknownTab` | `unknown_tab` | `no tab has that id` |
| `LastTab` | `last_tab` | `the last tab cannot be closed` |
| `PinnedTab` | `pinned_tab` | `a pinned tab cannot be closed` |
| `NotClosable` | `not_closable` | `this tab cannot be closed` |
| `NotPinnable` | `not_pinnable` | `this tab cannot be pinned` |

短码唯一且稳定，全部为小写蛇形；`Display` 为固定英文，实现 `std::error::Error`。

## 测试

`panel_tabs::tests` 共 15 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `tab_spec_validation` | 空标题、纯空白、控制字符、超长被拒；恰好上限被接受；标题去空白 |
| `tab_bar_validation` | 空标签集、重复 id、超过上限被拒；恰好 `MAX_TABS` 被接受 |
| `selected_and_select` | 默认选中首个；`select` 切换；未知 id 被拒且选中不变；`ids`、`tab` 查询 |
| `visible_boundaries` | 全部放得下、恰好填满、一个都放不下三种边界 |
| `visible_zero_width_edges` | 宽度 0、标签宽度 0、按钮宽度超过栏宽 |
| `visible_reserves_the_overflow_button` | 需要溢出时先保留按钮，可见数随之减少 |
| `overflow_list_keeps_order` | 溢出 id 按栏内顺序；全部放得下为空表 |
| `close_rules` | 最后一标签、已固定、未知 id、不可关闭均被拒；正常关闭且选中仍合法 |
| `pin_rules` | 固定与取消固定；不可固定标签拒绝固定；未知 id 被拒 |
| `keyboard_wraps_both_ways` | Right 末尾环绕、Left 开头环绕 |
| `keyboard_handles_overflow_selection_and_no_visible` | 选中溢出标签回拉入可见窗口；无可见标签时 `Ignored` |
| `keyboard_enter_and_esc` | Enter 返回激活 id；Esc 关闭溢出并返回焦点信号 |
| `error_codes_are_unique_and_snake_case` | 11 个短码唯一、非空且为小写蛇形 |
| `error_display_and_std_error` | `Display` 固定英文；可作为 `std::error::Error` |
| `extreme_input_never_panics` | `u32::MAX`/0 宽度、`usize::MAX` 可见数、逐条关闭到剩一条均不 panic |

## 界面接入计划

本模块只是规则草稿，UI 接入放在后续任务：

- 标签栏渲染：宿主按 `visible_count` 决定显示的标签数，用 `overflow_tabs` 生成溢出菜单，
  点击标签调用 `select`，点击溢出按钮调用 `open_overflow`，读取 `selected` 高亮当前标签。
- 关闭与固定：关闭按钮的可用性依据 `TabSpec::closable`/`pinnable`，点击分别调用 `close`/`set_pinned`。
- 键盘：把 Left/Right/Enter/Esc 交给 `keyboard`，据此移动高亮、激活面板或收回焦点。
- 语言包：接入时标签标题、溢出菜单与关闭/固定提示等用户可见文案约需 24 条语言键，
  统一经 i18n 表（`docs/i18n.md`），本模块不放入任何非英文文案，也不引入语言包。
- 主题：沿用现有 `ui/theme.rs` 的高亮与面板配色，不修改该文件。

## 验证与 CI

```sh
cargo test -p tracedraw --lib panel_tabs
cargo clippy --workspace
```

CI 在固定工具链 1.97.0 上对库 crate 以 `-D warnings` 运行 clippy，本模块无告警；
`cargo build -p tracedraw` 与 `cargo test --workspace` 作为合并前门禁。

## 回退

撤销本 PR 的合并提交即可，无配置迁移、无数据清理、无外部服务需要回滚。
