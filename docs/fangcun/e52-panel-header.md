# E52 面板标题规格（Issue #269）

## 界面接入

`ui/panel_header.rs` 与 `panel_header.rs` 负责绘制和数据校验。AI 生图、助手共用
`ui/dockers.rs` 的拖拽、停靠和右键菜单，标题栏中的徽标分别统计生成结果和当前选区。
固定按钮复用原菜单的面板锁定状态。打开其他面板时，锁定的面板留在原位。悬浮面板
保留关闭操作，折叠和固定仅适用于停靠状态。

连接管理嵌在助手面板中，徽标显示已就绪的通道数和总数。单击标题或展开图标均可
切换原有折叠状态。该行只显示展开或折叠操作，避免误关整个助手。

三个入口的高度都取自 `dockers::TITLE_H`。先预留可用操作按钮的热区，然后放置计数
和图标，最后按实际字体测量标题并用省略号截断。鼠标提示和按钮的无障碍名称都使用
当前语言。标题过长时仍能悬停查看全文。

## 范围与边界

本模块提供一个可复用的「面板标题」数据模型，供停靠面板与侧边面板共用：可选的前置图标键、
受限标题、可选计数徽标，以及右侧固定三枚动作（折叠、固定、关闭）。模块只做数据与规则，
不绘制界面、不引用语言包，也不改动主题或面板。

- 纯逻辑：不使用 `std::fs`、`std::env`、`std::process`、`SystemTime`、`Instant`、网络或线程。
- 非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不对用户或文件数据做裸索引。
- 版次 2021；代码与注释为英文；全文不含破折号（em dash）。

## 布局

一行标题从左到右依次为：

1. 可选前置图标键（`icon`），ASCII，用作图标查找键，不是图片本身。
2. 受限标题（`title`），非空、长度受限、无控制字符。
3. 可选计数徽标（`badge`），上限 `MAX_BADGE`，超过时标签带 `+`。
4. 右侧固定动作区（`actions`），顺序恒为折叠、固定、关闭。

## 动作表

`HeaderAction` 三枚动作，`id()` 为稳定短码，`order()` 为固定次序，`ALL` 按此顺序排列。

| 变体 | `id()` | `order()` | 默认状态 | 可用时 tooltip 与 a11y 名 |
|---|---|---|---|---|
| `Collapse` | `collapse` | 0 | 可用、未激活 | `Collapse panel` |
| `Pin` | `pin` | 1 | 可用、未激活 | `Pin panel`（激活时为 `Unpin panel`） |
| `Close` | `close` | 2 | 可用、未激活 | `Close panel` |

`ActionState` 记录每个动作的可用性（`available`）与激活态（`active`）：

- 构造：`available(action)`、`unavailable(action)`、`active(action)`、`new(action, available, active)`。
- 设置：`with_available(bool)`、`with_active(bool)`。
- 访问：`action()`、`is_available()`、`is_active()`、`state_code()`、`tooltip()`、`a11y_name()`。
- `state_code()`：`unavailable`（不可用）、`active`（可用且激活）、`available`（可用且未激活）。
- 固定英文文案：未激活的 `Pin` 为 `Pin panel`，激活的 `Pin` 为 `Unpin panel`；
  不可用的动作文案追加 ` (unavailable)` 后缀。

## 截断规则

`truncate(width_px, char_width_px) -> TitleFit` 把标题裁到可用像素宽，返回可见文本与是否截断：

- 可用字符槽 `available = width_px / char_width_px`（只取整像素，结果确定）。
- 标题字符数不超过 `available`：整条显示，`truncated = false`。
- 超出：保留 `available - 1` 个字符并追加省略号 `ELLIPSIS`（`…`），`truncated = true`。
- 宽度或字符宽为 0：放不下任何字符，可见文本为空，`truncated = true`。
- 仅一个字符槽（`available = 1`）：只显示省略号。

| 场景 | 输入（标题 6 字符，字符宽 10） | 结果 |
|---|---|---|
| 恰好容纳 | `truncate(60, 10)` | `abcdef`，未截断 |
| 差一个字符槽 | `truncate(50, 10)` | `abcd…`，已截断 |
| 差一个像素不足以多一槽 | `truncate(59, 10)` | `abcd…`，已截断 |
| 仅一槽 | `truncate(10, 10)` | `…`，已截断 |
| 极窄 | `truncate(5, 10)` | 空串，已截断 |
| 零宽 | `truncate(0, 10)` | 空串，已截断 |
| 字符宽为零 | `truncate(100, 0)` | 空串，已截断 |

`TitleFit` 提供 `text()`、`truncated()`、`into_text()`。

## 无障碍命名规则

- 整体标题：`header_a11y_name()` 返回固定模式 `{title} panel`，例如标题 `Layers` 得到 `Layers panel`。
- 动作：`a11y_name()` 与 `tooltip()` 使用同一组固定英文文案。
- 固定等相关：`Pin` 未激活为 `Pin panel`，激活为 `Unpin panel`，其余动作文案不随激活态变化。
- 不可用描述：不可用动作文案带 ` (unavailable)` 后缀，读屏与提示都能说明「当前不可用」。

## 常量

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_TITLE_CHARS` | `200` | 标题字符上限，超出被拒（不静默截断） |
| `MAX_ICON_CHARS` | `32` | 图标键字符上限 |
| `MAX_BADGE` | `999` | 计数徽标上限，超出被夹到此值 |
| `ELLIPSIS` | `…` | 标题被截断时的省略号字符 |

## 校验规则

标题 `validate_title`（顺序确定）：

1. 含控制字符 → `TitleHasControl`。
2. 去首尾空白后为空 → `EmptyTitle`。
3. 去首尾空白后长度超过 `MAX_TITLE_CHARS` → `TitleTooLong`。
4. 通过则存储去首尾空白的文本。

图标键 `validate_icon`（顺序确定）：

1. 为空 → `EmptyIcon`。
2. 长度超过 `MAX_ICON_CHARS` → `IconTooLong`。
3. 非 ASCII → `IconNotAscii`。

## 接口

| 项 | 说明 |
|---|---|
| `HeaderAction` | `Collapse`、`Pin`、`Close`；`ALL`、`id()`、`order()` |
| `ActionState` | 单动作可用性与激活态；构造、设置、访问、`state_code()`、`tooltip()`、`a11y_name()` |
| `HeaderBadge` | 计数徽标；`new(count)`、`count()`、`is_capped()`、`is_empty()`、`label()` |
| `PanelHeaderSpec` | 标题本体；`new(title)`、`with_icon`、`with_badge`、`with_action`、`title()`、`icon()`、`badge()`、`badge_label()`、`action()`、`actions()`、`header_a11y_name()`、`truncate()` |
| `TitleFit` | 截断结果；`text()`、`truncated()`、`into_text()` |
| `HeaderError` | 构建拒绝原因；`code()`、英文 `Display`、`std::error::Error` |

构建方式（链式）：

```rust
let spec = PanelHeaderSpec::new("Layers")?
    .with_icon("layers")?
    .with_badge(12)
    .with_action(ActionState::active(HeaderAction::Pin));
```

- `new` 默认带三枚可用且未激活的动作（折叠、固定、关闭），无图标、无徽标。
- `with_action` 覆盖指定动作的状态，读回 `actions()` 时仍按固定折叠、固定、关闭顺序。
- `actions()` 与 `action(action)` 返回不可变引用，调用方只读。

## 错误码

`HeaderError` 的稳定短码与英文说明（固定文本，不回显任何输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `EmptyTitle` | `empty_title` | `the panel title is empty` |
| `TitleTooLong` | `title_too_long` | `the panel title is too long` |
| `TitleHasControl` | `title_has_control` | `the panel title has a control character` |
| `EmptyIcon` | `empty_icon` | `the panel icon key is empty` |
| `IconTooLong` | `icon_too_long` | `the panel icon key is too long` |
| `IconNotAscii` | `icon_not_ascii` | `the panel icon key is not ASCII` |

## 测试

`panel_header::tests` 共 13 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `action_order_and_ids` | `ALL` 顺序；三动作 `id()`；`order()` 次序 |
| `defaults` | 默认标题、无图标、无徽标；三动作可用且未激活；固定顺序；宽标题整条显示 |
| `badge_bounds_and_zero` | 零徽标；小计数；恰好上限；超上限记 `999+`；`u32::MAX` 夹到上限 |
| `title_validation` | 空、纯空白、含控制字符、超长被拒；恰好上限通过并去空白 |
| `icon_validation` | 空、超长、非 ASCII 被拒；合法键被存储 |
| `truncation_boundaries` | 恰好容纳整条；差一槽追加省略号；差一像素不多一槽 |
| `truncation_very_narrow_and_zero` | 极窄为空；仅一槽为省略号；零宽与字符宽为零为空 |
| `a11y_names_pin_states` | 标题 a11y；`Pin` 未激活与激活文案；折叠/关闭固定文案；仅改激活态翻转固定文案 |
| `unavailable_action_described` | 不可用 `state_code` 与 ` (unavailable)` 后缀；可用/激活状态码 |
| `with_action_replaces_and_keeps_order` | 覆盖状态后仍为固定顺序；固定激活、关闭不可用 |
| `error_codes_are_unique_and_non_empty` | 六个错误短码唯一且非空 |
| `error_display_and_trait_object` | `Display` 文案正确；可作为 `std::error::Error` |
| `extreme_input_never_panics` | 极大/极小宽度；字符上限标题；截断不 panic |

## 验证与回退

`ui_pr370_shots` 在 180、340 逻辑像素宽度下绘制两个停靠标题，检查操作按钮的
AccessKit 名称和点击范围，模拟固定、取消固定、折叠、关闭。连接管理沿用“未展开
不显示凭据”的已有测试。100% 和 150% 离线渲染与运行结果见 PR，原生窗口拖拽
仍需实机检查。

```sh
cargo test -p tracedraw --lib panel_header
cargo test -p tracedraw --lib ui::connections
cargo test -p tracedraw --lib ui::dockers
```

回退本 PR 可恢复原标题栏，面板锁定与折叠沿用既有存储。
