# E62 AI 结果卡片悬浮操作栏模型（Issue #279）

- 日期：2026-12-27
- 基线：`origin/main` `d219e2a`
- 分支：`feat/e62-ai-result-actions`
- 实现：`apps/tracedraw/src/ai_result_actions.rs`（纯逻辑，不依赖界面、语言包、网络、时钟、线程、文件系统或环境变量，wasm32 安全）
- 规格来源：Issue #279「AI 结果卡片悬浮操作栏」与任务书

## 范围与边界

本模块是 AI 结果卡片悬浮操作栏的纯逻辑模型：给定结果的状态与标志位，回答「卡片提供哪些动作、每个动作为何被禁用、操作栏按什么顺序排列、哪个是主操作」，并提供一个悬浮态状态机处理显示、隐藏与键盘焦点移动。

模块不包含任何界面、语言字符串或语言包，也不改动 AI 面板；真正的悬浮栏绘制、提示文案、语言键与多语言界面适配留待后续接入。模块不读写文件、不读环境变量、不启动进程、不取时钟、不建线程、不发网络请求，因此原生与 wasm32 行为一致，可独立测试。

## 状态表 `ResultStatus`

| 状态 | `code()` | 含义 |
|---|---|---|
| `Pending` | `pending` | 仍在生成，尚无图片 |
| `Ready` | `ready` | 已有可用图片 |
| `Failed` | `failed` | 生成失败，没有图片 |
| `Discarded` | `discarded` | 已丢弃，结果不再存在 |

## 动作表 `ResultAction`

| 动作 | `code()` | 含义 |
|---|---|---|
| `Insert` | `insert` | 将图片插入文档 |
| `Compare` | `compare` | 与上一个结果比较 |
| `Reroll` | `reroll` | 重新生成该结果 |
| `Discard` | `discard` | 从面板丢弃该结果 |
| `SaveAs` | `save_as` | 将图片另存为文件 |

## 可用性与禁用原因

模型由状态与四个标志位构成：`selected`（本卡片为当前选中结果）、`has_previous`（存在可比较的上一个结果）、`can_reroll`（该结果允许重新生成）、`busy`（有生成任务正在运行）。

下表为「最佳标志位」下的状态门控：`selected = true`、`has_previous = true`、`can_reroll = true`、`busy = false`。「可用」表示该动作可点，「原因」表示被禁用及其 `DisabledReason`。

| 状态 \ 动作 | `Insert` | `Compare` | `Reroll` | `SaveAs` | `Discard` |
|---|---|---|---|---|---|
| `Pending` | 原因 `not_ready` | 原因 `not_ready` | 原因 `not_ready` | 原因 `not_ready` | 可用 |
| `Ready` | 可用 | 可用 | 可用 | 可用 | 可用 |
| `Failed` | 原因 `result_failed` | 原因 `result_failed` | 可用 | 原因 `result_failed` | 可用 |
| `Discarded` | 原因 `result_discarded` | 原因 `result_discarded` | 原因 `result_discarded` | 原因 `result_discarded` | 原因 `result_discarded` |

标志位对可用性的影响（在状态本身允许该动作的前提下）：

| 标志位 | 受影响动作 | `DisabledReason` | 说明 |
|---|---|---|---|
| `selected = false` | `Compare` | `not_selected` | 只有选中的结果可比较 |
| `has_previous = false` | `Compare` | `no_previous` | 没有可比较的上一个结果 |
| `can_reroll = false` | `Reroll` | `reroll_unavailable` | 该结果不允许重新生成 |
| `busy = true` | `Reroll` | `busy` | 已有生成任务在运行，无法立刻重新生成 |

判定顺序（保证原因稳定、可预期）：

- 先判状态：`Pending` 报 `not_ready`，`Failed` 对需要就绪图片的动作报 `result_failed`，`Discarded` 一律报 `result_discarded`。
- `Compare` 在状态允许后，先判 `selected`（报 `not_selected`），再判 `has_previous`（报 `no_previous`）。
- `Reroll` 在状态允许后，先判能力 `can_reroll`（报 `reroll_unavailable`），再判 `busy`（报 `busy`）。能力作为持久属性优先于临时的繁忙状态。
- `busy` 只禁用 `Reroll`；`Insert`、`Compare`、`SaveAs`、`Discard` 等本地动作在生成进行中仍可用。

## 禁用原因表 `DisabledReason`

| 原因 | `code()` | 英文 `Display` |
|---|---|---|
| `NotReady` | `not_ready` | `the result is still pending` |
| `ResultFailed` | `result_failed` | `the result has failed` |
| `ResultDiscarded` | `result_discarded` | `the result has been discarded` |
| `NotSelected` | `not_selected` | `the result is not selected` |
| `NoPrevious` | `no_previous` | `there is no previous result to compare with` |
| `RerollUnavailable` | `reroll_unavailable` | `this result cannot be rerolled` |
| `Busy` | `busy` | `a generation is already running` |

## 排序与主操作

固定排列顺序为 `Insert`、`Compare`、`Reroll`、`SaveAs`、`Discard`（常量 `ALL_ACTIONS`）。`ordered_actions()` 在该顺序上过滤出当前可用的动作并返回；`primary_action()` 返回 `ordered_actions()` 的第一项，无可动作时为 `None`。`MAX_ACTIONS` 为 `5`，即所有动作的总数，也是操作栏可容纳的上限。

由于以「首个可用动作」定义主操作，主操作随状态和标志位自然变化：`Ready` 时为 `Insert`；`Failed`（可重新生成）时为 `Reroll`；`Pending` 时唯一可用动作是 `Discard`，故主操作为 `Discard`；`Discarded` 时无可用动作，主操作为 `None`。

## 悬浮态与键盘规则 `HoverState`

`HoverState` 保存 `visible` 与 `focus: Option<usize>`（焦点为 `ordered_actions()` 中的下标）。新建时隐藏、无焦点。

| 方法 | 键 / 触发 | 行为 |
|---|---|---|
| `show(actions) -> bool` | 指针悬停 | 显示操作栏并将焦点置于首个可用动作；无可用动作时保持隐藏、清空焦点并返回 `false` |
| `hide()` | 指针离开 | 隐藏操作栏并清空焦点 |
| `move_left(actions) -> Option<ResultAction>` | Left | 焦点移到上一个可用动作；从首个回绕到末个；隐藏或无动作时返回 `None` |
| `move_right(actions) -> Option<ResultAction>` | Right | 焦点移到下一个可用动作；从末个回绕到首个；隐藏或无动作时返回 `None` |
| `confirm(actions) -> Option<ResultAction>` | Enter | 返回当前焦点动作，不改变栏状态；隐藏或无焦点时返回 `None` |
| `escape()` | Esc | 隐藏操作栏并清空焦点，等价于 `hide()` |
| `focused(actions) -> Option<ResultAction>` | 查询 | 返回当前焦点动作，隐藏或无焦点时为 `None` |
| `is_visible()` / `focus_index()` | 查询 | 是否显示；焦点下标或 `None` |

焦点安全规则：焦点下标始终夹在当前可用动作列表内。若可用动作数量变化（例如卡片变为 `Pending` 只剩 `Discard`），越界的旧焦点回落到末项；若变为 `Discarded` 而无任何动作，`move_left` / `move_right` 返回 `None` 并清空焦点，绝不越界索引。

## 接口

| 项 | 说明 |
|---|---|
| `ResultStatus` | 四态；`code()`、`from_code()` |
| `ResultAction` | 五个动作；`code()`、`from_code()` |
| `DisabledReason` | 七种禁用原因；`code()`、英文 `Display` |
| `ResultActions` | 模型；`new(status, selected, has_previous, can_reroll, busy)` 与访问器 `status`、`selected`、`has_previous`、`can_reroll`、`busy`；`available(action)`、`disabled_reason(action)`、`ordered_actions()`、`primary_action()`、`require(action)` |
| `HoverState` | 悬浮态状态机；`new`、`is_visible`、`focus_index`、`show`、`hide`、`focused`、`move_left`、`move_right`、`confirm`、`escape` |
| `ResultActionError` | 类型化拒绝；`code()`、英文 `Display`、`std::error::Error` |
| 常量 | `MAX_ACTIONS = 5`、`ALL_STATUSES`、`ALL_ACTIONS`、`ALL_REASONS` |

`ResultActions::require(action)` 在动作可用时返回 `Ok(())`，否则返回 `Err(ResultActionError::Unavailable(reason))`，便于调用方在真正执行前做类型化校验。

## 错误码 `ResultActionError`

稳定短码与英文固定说明（不回显任何用户输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `UnknownStatus` | `unknown_status` | `unknown result status code` |
| `UnknownAction` | `unknown_action` | `unknown result action code` |
| `Unavailable(DisabledReason)` | `action_unavailable` | `action unavailable: <原因 Display>` |

三个短码唯一且非空；`Unavailable` 与其它两者短码不同，具体原因由所携带的 `DisabledReason` 的 `Display` 展开，整体可作为 `std::error::Error` 使用。`from_code` 对未知状态码返回 `UnknownStatus`，对未知动作码返回 `UnknownAction`，均不静默兜底。

## 测试

`ai_result_actions::tests` 共 19 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `status_codes_are_unique_and_stable` | 四状态短码固定、非空、唯一、可回环解析 |
| `action_codes_are_unique_and_stable` | 五动作短码固定、非空、唯一、可回环解析 |
| `ready_selected_result_offers_every_action` | `Ready` 且标志位齐备时全部动作可用、无原因、`require` 为 `Ok` |
| `availability_by_status` | 四种状态下的可用动作集合（含 `Discarded` 全禁用） |
| `disabled_reasons_follow_status` | 各状态下的禁用原因（`not_ready`、`result_failed`、`result_discarded`） |
| `compare_requires_selection_and_previous` | `Compare` 依 `selected` 与 `has_previous` 的判定顺序 |
| `ordering_and_primary_action` | 排列顺序与主操作，含 `Failed`、`Pending`、`Discarded` 及部分可用组合 |
| `busy_disables_reroll_only` | `busy` 仅禁用 `Reroll`，其余本地动作仍可用，主操作不变 |
| `reroll_requires_capability` | `can_reroll = false` 报 `reroll_unavailable`，且能力优先于 `busy` |
| `hover_show_and_hide` | 显示、隐藏、`escape`、默认态相等、无动作时不显示 |
| `keyboard_left_right_wrap` | Left / Right 在五个动作上前后回绕 |
| `keyboard_enter_and_escape` | Enter 返回焦点动作且不改状态；Esc 隐藏后导航无效 |
| `hover_wraps_over_available_actions_only` | 仅在可用动作上回绕，含单动作栏自回绕 |
| `hover_recovers_when_available_actions_change` | 可用动作减少或清空时焦点回落、不越界 |
| `unknown_codes_are_refused` | 未知或大小写不符的状态码 / 动作码被拒 |
| `require_refuses_unavailable_action` | `require` 以 `Unavailable` 拒绝不可用动作 |
| `reason_and_error_codes_are_unique` | 七个原因短码唯一；错误短码唯一且 `unavailable` 共用 |
| `error_display_and_error_trait` | `Display` 文本正确；可作 `std::error::Error` 并装箱 |
| `no_panic_on_every_flag_combination` | 四状态乘 16 种标志组合全遍历，排序、主操作、原因、悬浮导航均不 panic 且索引不越界 |

## 集成计划（后续）

- 界面：在结果卡片上叠加悬浮操作栏，按 `ordered_actions()` 渲染按钮并以 `primary_action()` 高亮主操作；用 `disabled_reason()` 生成禁用态与提示；键盘焦点交给 `HoverState`，把 Left / Right / Enter / Esc 映射到对应方法。
- 多语言：接入时需补齐约 24 个语言键，覆盖 5 个动作标签、4 个状态标签、7 个禁用原因提示，以及操作栏标题与屏幕阅读器文案，并在 24 种界面语言下检查文案截断与布局。
- 边界：本模块不改动 AI 面板，也不含语言包；界面接入作为独立改动的范围。
- 接入时保持主操作与可用性判定在此模块内，界面只读结果，避免在 UI 代码里重复规则。

## CI 说明

本模块为纯逻辑，无平台或第三方依赖，原生与 wasm32 一致。由 CI 在固定工具链 1.97.0 上运行 `cargo test --workspace` 与 `cargo clippy --workspace`（库 crate 加 `-D warnings`）；本地可用 `cargo test -p tracedraw --lib ai_result_actions` 单测本模块。本次提交仅含纯逻辑与文档，无界面改动，无需视觉检查。

## 回退

撤销本 PR 的合并提交即可。无配置迁移、无服务变更、无数据清理，也不影响其它模块。
