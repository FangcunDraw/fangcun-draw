# E58 AI 生成面板顶部模式切换与吸附操作栏（Issue #275）

## 基线

- 基线提交：`d219e2a`
- 分支：`feat/e58-ai-panel-chrome`
- 本次只新增纯逻辑视图模型，供 AI 生成面板顶部模式切换与吸附操作栏使用，不绘制界面，
  不引用语言包，也不改动 AI 面板本体。

## 范围与边界

- 纯逻辑：不使用 `std::fs`、`std::env`、`std::process`、`SystemTime`、`Instant`、网络或线程。
- 非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不对用户或文件数据做裸索引。
- 版次 2021；代码与注释为英文；全文不含破折号（em dash）。
- 改动恰为三处：新增模块 `apps/tracedraw/src/ai_panel_chrome.rs`；在 `lib.rs` 增加
  一行 `mod ai_panel_chrome;`；新增本说明文件。

## 模式（PanelMode）

`PanelMode` 三枚顶层模式，`id()` 为稳定短码，`index()` 为固定次序，`ALL` 按此顺序排列，
`title_key()` 返回标题的 i18n 键（模块本身不含文案）。

| 变体 | `id()` | `index()` | `title_key()` |
|---|---|---|---|
| `Generate` | `generate` | 0 | `ai.panel.mode.generate` |
| `Edit` | `edit` | 1 | `ai.panel.mode.edit` |
| `Reference` | `reference` | 2 | `ai.panel.mode.reference` |

- `default_mode()` 返回 `Generate`，新面板默认停在此模式。
- `parse(id)` 精确匹配：空串被拒为 `EmptyId`，未知短码被拒为 `UnknownMode`，区分大小写与首尾空白。

## 模式切换（ModeSwitch）

`ModeSwitch` 记录当前选中模式并提供切换：

| 方法 | 说明 |
|---|---|
| `new()` | 停在 `default_mode()`，即 `Generate` |
| `selected()` | 当前模式 |
| `select(mode)` | 直接选中 |
| `select_by_id(id)` | 按短码选中，返回 `Result`，被拒时选择不变 |
| `left()` / `right()` | 键盘左右移动，越界环绕，返回移动后的模式 |
| `title()` | 当前模式标题的 i18n 键 |
| `title_keys()` | 全部模式标题 i18n 键，按 `ALL` 顺序，供绘制页签 |

环绕规则：在 `Generate` 按左跳到 `Reference`，在 `Reference` 按右跳回 `Generate`，多次按键不会卡住。

## 动作（BarAction）

`BarAction` 四枚动作，`id()` 为稳定短码，`order()` 为固定次序，`ALL` 按此顺序，`label_key()`
返回标签的 i18n 键。

| 变体 | `id()` | `order()` | `label_key()` |
|---|---|---|---|
| `Start` | `start` | 0 | `ai.panel.action.start` |
| `Cancel` | `cancel` | 1 | `ai.panel.action.cancel` |
| `Retry` | `retry` | 2 | `ai.panel.action.retry` |
| `Save` | `save` | 3 | `ai.panel.action.save` |

`parse(id)` 同样精确匹配，空串被拒为 `EmptyId`，未知短码被拒为 `UnknownAction`。

## 动作可用性与原因（ActionState / BlockReason）

`ActionState` 记录单个动作的可用性 `available` 与不可用原因 `reason`：

- 构造：`available(action)`、`unavailable(action, reason)`、`default_for(action)`。
- 访问：`action()`、`is_available()`、`reason()`、`reason_code()`。
- `reason_code()`：可用时为 `ready`，否则为原因短码。

`BlockReason` 的稳定短码：

| 变体 | `code()` | 含义 |
|---|---|---|
| `NotRunning` | `not_running` | 无运行中的任务，无法取消 |
| `Busy` | `busy` | 有任务在跑，需等待 |
| `NoInput` | `no_input` | 缺少提示词，无法开始 |
| `NoResult` | `no_result` | 尚无结果，无法重试或保存 |
| `NothingToSave` | `nothing_to_save` | 结果已保存且未变化 |

`ActionBar::new()` 的空闲默认态：`Start` 可用（`ready`）；`Cancel` 不可用（`not_running`）；
`Retry` 不可用（`no_result`）；`Save` 不可用（`no_result`）。

`ActionBar` 提供 `with_state(state)` 覆盖单个动作、`state(action)` 读取单个动作、
`actions()` 按 `ALL` 固定顺序返回全部动作、`available_count()` 统计可用数。
动作数上限恒为 `MAX_ACTIONS`。

## 吸附规则

共享函数 `sticky_visible(scroll_offset, threshold_px, header_height_px) -> bool`：

1. 先对三个长度做净化：非有限或负数一律按 `0` 计。
2. 吸附点 `pin = threshold_px + header_height_px`。
3. 当 `scroll_offset >= pin` 时为吸附，否则不吸附（闭区间，恰好等于即吸附）。

边界确定（设阈值 `t`、标题高度为 `0`）：

| 场景 | 输入 | 结果 |
|---|---|---|
| 顶部 | `scroll = 0` | 不吸附 |
| 差一像素 | `scroll = t - 1` | 不吸附 |
| 恰好阈值 | `scroll = t` | 吸附 |
| 极大偏移 | `scroll = 1_000_000` | 吸附 |
| 标题高度累加 | `t = 40, header = 10`，`scroll = 49 / 50` | 不吸附 / 吸附 |

`StickyState` 为共享的吸附状态机：`new()` 从不吸附开始，`is_visible()` 读取当前是否吸附，
`update(scroll, threshold, header)` 用同一规则更新并返回结果（存储值与返回值一致），
`reset()` 复位为不吸附。`ActionBar::sticky_visible(...)` 亦委托同一规则，确保界面各处一致。

## 常量

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_ACTIONS` | `4` | 操作栏动作上限，等于 `BarAction::ALL` 长度 |
| `MAX_MODES` | `3` | 顶层模式上限，等于 `PanelMode::ALL` 长度 |

## 接口

| 项 | 说明 |
|---|---|
| `PanelMode` | `Generate`/`Edit`/`Reference`；`ALL`、`default_mode()`、`id()`、`title_key()`、`index()`、`parse()` |
| `ModeSwitch` | `new()`、`selected()`、`select()`、`select_by_id()`、`left()`、`right()`、`title()`、`title_keys()` |
| `BarAction` | `Start`/`Cancel`/`Retry`/`Save`；`ALL`、`id()`、`label_key()`、`order()`、`parse()` |
| `ActionState` | 单动作可用性；`available()`、`unavailable()`、`default_for()`、`action()`、`is_available()`、`reason()`、`reason_code()` |
| `ActionBar` | `new()`、`with_state()`、`state()`、`actions()`、`available_count()`、`sticky_visible()` |
| `sticky_visible()` | 共享吸附规则自由函数 |
| `StickyState` | `new()`、`is_visible()`、`update()`、`reset()` |
| `ChromeError` | `ALL`、`code()`、英文 `Display`、`std::error::Error` |

## 错误码

`ChromeError` 的稳定短码与英文说明（固定文本，不回显输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `EmptyId` | `empty_id` | `the id is empty` |
| `UnknownMode` | `unknown_mode` | `the id does not name a known mode` |
| `UnknownAction` | `unknown_action` | `the id does not name a known action` |

## 测试

`ai_panel_chrome::tests` 共 15 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `mode_ids_and_round_trip` | `ALL` 长度与顺序；三模式 `id()`；`index()`；`parse` 往返 |
| `default_mode_is_generate` | 默认模式；`ModeSwitch::new()` 与 `default()` 一致 |
| `select_changes_the_shown_mode` | `select` 与 `select_by_id` 生效 |
| `keyboard_left_right_wrap` | 左右移动与两端环绕 |
| `mode_title_keys` | `title()` 与 `title_keys()`；三标题键互不相同 |
| `action_defaults_and_reasons` | 空闲默认可用性与原因码；可用数 |
| `action_availability_and_reasons` | 可用/不可用构造；各原因码；覆盖后统计 |
| `action_order_and_max` | `actions()` 固定顺序；`MAX_ACTIONS`；`order()` 一致 |
| `sticky_visibility_boundaries` | `0`、`threshold-1`、`threshold`、极大；标题高度累加；`ActionBar` 委托 |
| `sticky_state_transitions` | `update` 翻转、`reset`、`default` 等价 |
| `invalid_mode_refused` | 空串/未知模式被拒；被拒后选择不变 |
| `action_ids_and_parse` | 四动作 `id()`；`parse` 往返；空串/未知动作被拒 |
| `error_codes_unique_and_english` | 三错误码唯一、非空、蛇形小写 |
| `error_display_and_trait_object` | `Display` 英文；可作 `std::error::Error` |
| `extreme_inputs_never_panic` | 极端偏移/阈值/标题高度不 panic；键盘多次按键仍在合法模式 |

## 集成计划

- 面板头部（下一步）：在 AI 生成面板顶部放置模式切换，读取 `title_keys()` 生成本地化标签，
  点击或键盘左右时调用 `select` / `left` / `right`。
- 吸附操作栏（下一步）：面板主体滚动时回传 `scroll_offset`、`threshold_px`、`header_height_px`，
  调用 `sticky_visible` 或驱动的 `StickyState` 决定操作栏是否吸附在顶部。
- 操作栏绘制：按 `actions()` 固定顺序绘制，依据 `is_available()` 与 `reason_code()` 置灰并显示提示。
- 语言键：后续将新增约 24 个语言键（3 个模式标题、4 个动作标签，以及面板标题、提示与后续屏幕），
  统一经 `docs/i18n.md` 登记后接入，本模块只返回键名载文案。
- 本模块不改动 AI 面板本体，接入时仅新增调用。

## CI 说明

按要求本次不运行 cargo。集成到流水线后应在团队固定工具链 1.97.0 上执行下列命令，
并保持 `clippy` 无警告（库 crate 以 `-D warnings` 运行）：

```sh
cargo test -p tracedraw --lib ai_panel_chrome
cargo clippy --workspace
```

## 回退

删除 `apps/tracedraw/src/ai_panel_chrome.rs`、移除 `lib.rs` 中 `mod ai_panel_chrome;` 一行、
删除本说明文件即可完整回退，AI 面板既有行为不受影响。
