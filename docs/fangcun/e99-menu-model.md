# E99 统一右键菜单模型（Issue #316）

- 日期：2026-12-27
- 基线：`origin/main` `4f08fc3`
- 分支：`feat/e99-menu-model`
- 实现：`apps/tracedraw/src/menu_model.rs`（纯逻辑，不依赖界面渲染、网络、时钟、文件、环境变量、进程或线程，wasm32 可编译）
- 规格来源：Issue #316「统一右键上下文菜单模型」与任务书

## 范围与边界

为画布、图层、历史等面板的统一右键上下文菜单提供纯逻辑模型：菜单行（图标键、右对齐快捷键文本、分组分隔线、危险样式、禁用项及固定原因、子菜单箭头）、长菜单的有界滚动分段，以及键盘导航状态机（上、下、回车、Esc、左、右）。

画布和图层复用已有上下文菜单的动作、显示设置和快捷键导航。历史记录用 MenuModel 生成分组，点击只提交目标位置，由原历史面板完成跳转。

## 排序与危险项置末规则

`MenuModel` 在构建时对调用方提供的分组做一次固定的规范化排序，规则稳定、可预测：

1. 每组内部保持调用方给定顺序（同一组内不改动相对次序）。
2. 组与组之间插入一条分组分隔线；空组被丢弃，避免出现连续分隔线。
3. 所有 `danger` 为真的危险项（如删除、清空、移除）从各组中取出，按原相对顺序汇总到最后一个组，使每个危险项始终画在菜单最底部，远离习惯性点击的位置；危险项之间的相对顺序保持不变。

- `MenuModel::new(items)` 视作单个组；`MenuModel::with_groups(groups)` 视作多个组。
- 分组数减一即为分隔线数量（`separators()`）；单组菜单没有分隔线，单组含危险项时恰好一条分隔线，把普通项与危险项分开。
- `groups()` 返回规范化后的分组；`items()` 按绘制顺序（忽略分隔线）遍历全部行；`flat_item(index)` 按下标取行；`find(id)` 按稳定 id 查找。

## 禁用原因

禁用行必须带一个固定原因，启用行不得携带原因（构建时校验）。原因带稳定短码与固定英文提示，供悬停提示使用。

| 变体 | `code()` | 英文提示 |
|---|---|---|
| `SelectionRequired` | `selection_required` | Select something first |
| `Locked` | `locked` | This object is locked |
| `ReadOnly` | `read_only` | The document is read-only |
| `EmptyClipboard` | `empty_clipboard` | The clipboard is empty |
| `NothingToUndo` | `nothing_to_undo` | There is nothing to undo |

- 禁用行不能获得键盘焦点：上、下导航直接跳过禁用行（见状态机）；禁用原因只通过悬停提示展示。

## 滚动分段

长菜单按每段最多 `MAX_VISIBLE_ITEMS = 12` 行切分为有界分段，单个菜单总行数不超过 `MAX_ITEMS = 256`。

- `scrolling(selected)` 按绘制顺序（忽略分隔线）把全部行切段，`selected` 为绘制顺序中的扁平下标；返回值 `Scrolling` 给出全部分段，并标记包含该下标的段。
- `MenuSegment { start, end }` 的 `end` 为不含端点，`contains(index)` 判断下标是否落在段内；`Scrolling::segment_of(index)` 返回包含该下标的段序号，`selected_segment()` 与 `selected()` 返回选中项所在段。
- 空菜单没有分段；`selected` 越界时不指向任何段。

## 键盘状态机

`MenuState` 描述一个已打开菜单的键盘导航。`selected` 是模型绘制顺序中的扁平下标，且始终指向启用行（导航只会落在启用行上，禁用行不可聚焦）。

| 按键 | 行为 |
|---|---|
| 打开（`open`） | 置为打开，选中第一个启用行，清除已开子菜单 |
| 上（`move_up`） | 移到上一个启用行，跳过禁用行，到顶回绕到末尾 |
| 下（`move_down`） | 移到下一个启用行，跳过禁用行，到底回绕到开头 |
| 右（`move_right`） | 选中行有子菜单时打开它并返回子菜单 id；不是子菜单或无子菜单 id 时返回 `None` |
| 左（`move_left`） | 关闭已打开的子菜单，返回是否确实关闭了 |
| 回车（`confirm`） | 选中行启用且不是子菜单时返回其 id；否则返回 `None`（不改变状态，调用方拿到 id 后自行关闭） |
| Esc（`close`） | 关闭菜单，清空选中项与已开子菜单 |

- 菜单关闭时，上、下、右、回车都不改变状态（`move_up` / `move_down` 直接返回，`confirm` / `move_right` 返回 `None`）。
- 全部为禁用行的菜单打开后没有选中项；无启用行时导航在一整圈内找不到目标即返回 `None`，不会死循环。

## 有界与安全

- `id`：1 至 `MAX_ID_CHARS = 64` 字符，不能为空或全空白，不能含控制字符。
- `label`：1 至 `MAX_LABEL_CHARS = 120` 字符（ASCII、中文或其他文字均可，按字符计数），不能为空或全空白，不能含控制字符。
- `icon`（可选）：存在时 1 至 `MAX_ICON_CHARS = 48` 字符，不能为空或含控制字符。
- `shortcut`（可选）：存在时 1 至 `MAX_SHORTCUT_CHARS = 32` 字符，不能为空或含控制字符。
- `submenu_id`（可选）：存在时 1 至 `MAX_ID_CHARS = 64` 字符，不能为空或含控制字符；只能出现在子菜单行上。
- 同一菜单内 id 唯一；总行数不超过 `MAX_ITEMS = 256`。
- 非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，不对用户或文件数据做裸下标访问；集合访问一律走 `get`、`iter`、`position`、`is_some_and` 等安全接口，任何输入都不会 panic。
- 不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、网络或线程；只使用 `std::collections::HashSet` 与 `std::fmt` 等 wasm32 可用接口。

## 接口

| 项 | 说明 |
|---|---|
| `MAX_ID_CHARS` / `MAX_LABEL_CHARS` / `MAX_SHORTCUT_CHARS` / `MAX_ICON_CHARS` | 各字段字符上限，`64` / `120` / `32` / `48` |
| `MAX_VISIBLE_ITEMS` / `MAX_ITEMS` | 每段最多行数 `12`、单菜单总行数上限 `256` |
| `DisabledReason` | 禁用原因：`SelectionRequired`、`Locked`、`ReadOnly`、`EmptyClipboard`、`NothingToUndo`；`ALL`、`code()`、`message()` 与 `Display` |
| `MenuItem` | 一行：稳定 id、有界 label、可选 icon / shortcut、`danger`、`enabled`、可选 `DisabledReason`、`submenu` 与可选 `submenu_id`；字段私有，提供只读访问器 |
| `MenuItem::new(id, label)` | 新建启用普通行；链式 `.with_icon()`、`.with_shortcut()`、`.as_danger()`、`.disabled(reason)`、`.as_submenu(submenu_id)` |
| `MenuItem` 访问器 | `id()`、`label()`、`icon()`、`shortcut()`、`is_danger()`、`is_enabled()`、`disabled_reason()`、`is_submenu()`、`submenu_id()` |
| `MenuModel::new(items)` | 由单个 `Vec<MenuItem>` 构建，返回 `Result<MenuModel, MenuError>` |
| `MenuModel::with_groups(groups)` | 由多个组构建，规范化排序并校验，返回 `Result<MenuModel, MenuError>` |
| `MenuModel` 方法 | `groups()`、`separators()`、`items()`、`len()`、`is_empty()`、`flat_item(index)`、`find(id)`、`scrolling(selected)` |
| `MenuSegment` | `start` / `end`（不含端点）、`len()`、`is_empty()`、`contains(index)` |
| `Scrolling` | `segments()`、`len()`、`is_empty()`、`selected_segment()`、`selected()`、`segment_of(index)` |
| `MenuState` | 状态机：`new()`、`is_open()`、`selected()`、`open_submenu()`、`open(&model)`、`move_down(&model)`、`move_up(&model)`、`move_right(&model)`、`move_left()`、`confirm(&model)`、`close()` |
| `MenuError` | 拒绝原因，带稳定短码 `code()`、英文 `Display` 与 `std::error::Error` |

## 错误码

`MenuError` 共 17 个变体，短码唯一、非空、snake_case，`Display` 为固定英文、不回显被拒输入：

| 变体 | `code()` |
|---|---|
| `EmptyId` | `empty_id` |
| `IdTooLong` | `id_too_long` |
| `InvalidId` | `invalid_id` |
| `EmptyLabel` | `empty_label` |
| `LabelTooLong` | `label_too_long` |
| `InvalidLabel` | `invalid_label` |
| `IconTooLong` | `icon_too_long` |
| `InvalidIcon` | `invalid_icon` |
| `ShortcutTooLong` | `shortcut_too_long` |
| `InvalidShortcut` | `invalid_shortcut` |
| `MissingDisabledReason` | `missing_disabled_reason` |
| `UnexpectedDisabledReason` | `unexpected_disabled_reason` |
| `SubmenuIdTooLong` | `submenu_id_too_long` |
| `InvalidSubmenuId` | `invalid_submenu_id` |
| `UnusedSubmenuId` | `unused_submenu_id` |
| `DuplicateId` | `duplicate_id` |
| `TooManyItems` | `too_many_items` |

## 测试

`menu_model::tests` 共 15 项离线测试，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `canonical_ordering_inserts_separators_and_moves_danger_last` | 多组规范化：组内顺序保留、危险项汇总到最后一组、分隔线数量 |
| `danger_relative_order_is_preserved` | 危险项相对顺序保留；单组含危险项时分隔线数量 |
| `enabled_and_disabled_items_carry_reasons` | 启用/禁用原因；禁用缺原因被拒；启用带原因被拒 |
| `find_returns_the_item_by_id` | 按 id 查找，含禁用项与不存在项 |
| `duplicate_ids_are_refused` | 跨组重复 id 被拒 |
| `empty_control_and_oversized_fields_are_refused` | 空 id / 空 label / 控制字符 / 超长 label、id、shortcut、icon / 非子菜单带 submenu_id 均被拒 |
| `too_many_items_is_refused` | 超过 `MAX_ITEMS` 被拒，恰好等于上限通过 |
| `scrolling_splits_long_menus_and_finds_the_selected_segment` | 30 行切 3 段、段边界、选中段定位、越界选中无段 |
| `move_up_and_down_skip_disabled_and_wrap` | 上下跳过禁用项、首尾回绕 |
| `move_right_returns_the_submenu_id` | 子菜单行右键返回 id、普通行返回 `None` |
| `move_left_closes_the_submenu` | 左键关闭子菜单、无子菜单时返回 false |
| `confirm_rules_for_enabled_submenu_and_selected` | 启用项可确认、子菜单不确认、禁用项不可选中、关闭时不确认 |
| `escape_closes_and_clears_state` | Esc 清空打开、选中与子菜单；关闭后导航无效 |
| `error_codes_are_unique_and_display_is_fixed` | 17 个错误短码唯一非空、`Display` 非空、实现 `std::error::Error`；5 个原因短码唯一、文本稳定 |
| `extreme_inputs_do_not_panic` | 空菜单、全禁用菜单、无子菜单 id 的子菜单、超大扁平下标均不 panic |

## 接入方式

`apps/tracedraw/src/lib.rs` 在 `mod media;` 与 `mod mesh_tool;` 之间新增一行：

```rust
mod menu_model;
```

画布、图层和历史面板共用菜单行、图标栏、快捷键、键盘焦点和长菜单滚动。危险项在同级操作的最后一组显示，使用当前主题的错误色。自定义顺序在各组内保持有效，隐藏命令和原有确认流程沿用原规则。窄窗口缩短标签，悬停时展示完整内容。历史面板支持回到所选步骤、撤销和重做，不新增删除历史记录的操作。

## 验证与回退

用 `cargo test -p tracedraw --lib -- menu_model:: context_menu_order ui_pr337_shots` 检验模型、排序和窄窗。设置 `FANGCUN_SHOTS` 输出 100% 与 150% 两档模拟截图，使用离线示例。撤销接入提交即可恢复原菜单，不改变文档数据。
