# E108 结果拖拽置入画布（Result Drop onto the Canvas）

对应 GitHub Issue #424（【开发任务】E108 结果拖拽置入画布）。本文件说明本次交付的纯逻辑模块的规则、接口与边界；实现见 `apps/tracedraw/src/ai_result_drop.rs`，本次不含界面、语言包与截图。

## 目标与范围

- 目标：为「把结果缩略图拖拽到画布直接置入」提供可测试的纯逻辑层：拖拽预览跟随指针、放置位置吸附、页面边界处理、Esc 取消无残留、不支持拖拽的平台回退为按钮置入。
- 范围（本次交付）：
  - 新增 `apps/tracedraw/src/ai_result_drop.rs`（纯逻辑，仅依赖 `std`）。
  - 在 `apps/tracedraw/src/lib.rs` 增加一行 `mod ai_result_drop;`（紧邻 `mod ai_result_actions;` 之后，不改动、不重排其他行）。
  - 新增本文件。
- 不在范围内（由后续 PR 负责）：界面接线（结果卡片的拖拽手势、画布上的预览绘制、Esc 键绑定）、语言包键、截图、`docs/features.md` 行、`docs/behavior/` 页面。
- 验收对应关系：
  - 拖拽预览跟随指针：`DropMachine::pointer_moved` + `preview_rect`，有测试。
  - 放置结果正确并可撤销：放置结果是纯值 `DropPlacement`（位置加尺寸），宿主据此生成一条可撤销命令；本模块不改动任何文档，天然可逆。
  - Esc 取消无残留：`DropMachine::cancel`，测试 `esc_cancel_leaves_no_residue` 断言机器回到 `Idle`、预览清空、携带结果与目标均不残留，且与新建机器相等。
  - 有拖拽逻辑测试：同文件 `#[cfg(test)] mod tests` 共 20 个确定性测试。
  - 不支持拖拽的平台回退为按钮置入：`DragSupport` + `fallback_action`。

## 模块边界与分工

- 本模块（`ai_result_drop`）：只做计算，不持有界面、不读文件、不联网、不起线程、不取时钟，不引用 `tracedraw_core` 或 `egui`，因此 wasm32 构建原样可用（不使用 `std::fs`、`std::env`、`std::process`、`std::time::Instant`、`SystemTime::now`）。
- 宿主（后续 PR）：把指针事件、Esc 按键、结果缩略图的 id 与尺寸交给本模块；把 `DropPlacement` 变成一条 `tracedraw_core::Command` 交给 `Engine::run`（一步撤销）；把 `Preview` 画到画布覆盖层；在平台不支持拖拽时改用 `fallback_action` 返回的按钮置入。
- 非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`、`unreachable!`，也不对外部数据做下标访问；一律用 `Result`、`.get()`、比较与饱和式取值。
- 模块首行是 `#![allow(dead_code)]`：目前尚无调用方。

## 公开接口

| 项目 | 说明 |
|---|---|
| `MAX_COORDINATE_MM` | 任何坐标允许的最大绝对值，100000 mm |
| `MIN_SIZE_MM` / `MAX_SIZE_MM` | 被拖拽结果单边允许的最小 / 最大值，0.01 mm / 20000 mm |
| `MIN_SNAP_STEP_MM` / `MAX_SNAP_STEP_MM` | 吸附步长允许的最小 / 最大值，0.001 mm / 1000 mm |
| `MAX_GUIDES` | 一组吸附参考线位置的上限，64 |
| `CanvasPoint` | `new(x, y) -> Result<CanvasPoint, DropError>`，`x()`、`y()` |
| `CanvasSize` | `new(width, height) -> Result<CanvasSize, DropError>`，`width()`、`height()` |
| `CanvasRect` | `new(x, y, width, height)`、`from_point_and_size(point, size)`，访问器 `x()`、`y()`、`width()`、`height()`、`right()`、`bottom()`、`origin()`、`size()` |
| `preview_rect(pointer, size) -> Result<CanvasRect, DropError>` | 预览矩形：左上角在指针上，尺寸取携带尺寸 |
| `SnapOptions` | `new(step, guides: &[f64]) -> Result<SnapOptions, DropError>`，`step()`、`guides() -> &[f64]` |
| `snap_value(value, &SnapOptions) -> Result<f64, DropError>` | 单轴吸附 |
| `snap_point(point, &SnapOptions) -> Result<CanvasPoint, DropError>` | 双轴吸附 |
| `PageFit` | `Inside(CanvasRect)` / `Clamped(CanvasRect)`，`rect()`、`was_clamped()` |
| `fit_to_page(placement, page) -> Result<PageFit, DropError>` | 页面边界判定与处理 |
| `DragSupport` | `Supported` / `Unsupported`，`ALL`、`code()`、`is_supported()` |
| `FallbackAction` | `PlaceWithButton`，`code()` |
| `fallback_action(support) -> Option<FallbackAction>` | 不支持拖拽时返回按钮置入动作，支持时返回 `None` |
| `DropPlacement` | `result_id()`、`rect()`、`origin()`、`size()` |
| `DropPhase` | `Idle` / `Dragging { result_id, size }` / `Hovering { result_id, size, target }` / `Placed { placement }` / `Cancelled`；`code()`、`is_idle()`、`is_terminal()`、`carried_id()`、`carried_size()`、`target()`、`placement()` |
| `DropOutcome` | `Started(CanvasRect)` / `Moved(CanvasRect)` / `EnteredTarget(CanvasRect)` / `LeftTarget` / `Placed(DropPlacement)` / `Cancelled`；`code()`、`is_terminal()`、`terminal_phase()`、`placement()` |
| `DropMachine` | `new()`（并实现 `Default`）、`phase()`、`is_idle()`、`preview()`、`carried_id()`、`carried_size()`、`target()`、`begin()`、`begin_with()`、`pointer_moved()`、`enter_target()`、`leave_target()`、`place()`、`cancel()`、`reset()` |
| `DropError` | `ALL`、`code(&self) -> &'static str`，实现 `Display` 与 `std::error::Error` |

## 架构说明

状态机 `DropMachine` 持有当前阶段 `DropPhase` 与预览 `Option<CanvasRect>`。合法迁移表：

| 当前阶段 | 迁移 | 结果阶段 |
|---|---|---|
| `Idle` | `begin` | `Dragging` |
| `Dragging` | `pointer_moved` | `Dragging` |
| `Dragging` | `enter_target` | `Hovering` |
| `Dragging` | `place` | `Placed` |
| `Dragging` | `cancel` | `Idle` |
| `Hovering` | `pointer_moved` | `Hovering` |
| `Hovering` | `leave_target` | `Dragging` |
| `Hovering` | `place` | `Placed` |
| `Hovering` | `cancel` | `Idle` |
| `Placed` | `reset` | `Idle` |
| `Cancelled` | `reset` | `Idle` |

- 其余任何迁移一律返回 `DropError::IllegalTransition`，并且机器保持原样（预览也不变），不 panic。
- `begin_with(support, ...)`：平台不支持拖拽时先返回 `DropError::DragUnsupported`，不做任何状态改变；宿主此时改用 `fallback_action`。
- 预览：`preview_rect(pointer, size)` = 左上角在指针上、尺寸为携带尺寸；同一指针必然得到同一矩形。预览若会越出坐标上限则返回 `DropError::CoordinateOutOfRange`，且原预览保持不变。
- 吸附：网格停靠点取最近的步长整数倍；恰好落在两个停靠点正中间时取离零更远的一侧（`f64::round` 的「远离零」规则），负零规整为普通零。参考线仅在「比网格停靠点更近」且「距离不超过半个步长」时生效；两条同样近的参考线取列表中靠前的一条；与网格停靠点一样近时网格优先。吸附结果若越出坐标上限则返回 `DropError::CoordinateOutOfRange`。
- 页面边界（明确二选一，两条分支都有测试）：
  - 能放进去就**夹取**（clamp）：`fit_to_page` 返回 `PageFit::Clamped`，只移动位置、**不改变尺寸**，结果必然落在页面内；本来就在页面内则返回 `PageFit::Inside`，不做任何移动。
  - 放不进去就**拒绝**（reject）：被拖拽结果比页面更宽或更高时返回 `DropError::PageTooSmall`，任何移动都放不下。
- 放置：`place(pointer, page, snap)` 先按 `snap` 吸附角点（`snap` 为 `None` 时角点就是指针），再按页面夹取或拒绝，成功后进入 `Placed` 并清空预览。失败（非法迁移或页面放不下）时拖拽保持原样，宿主可以重试或取消。
- Esc：`cancel` 把阶段置回 `Idle`、清空预览，携带的结果 id、尺寸与放置目标全部消失，机器与新建机器相等。
- 终态：`DropOutcome::Placed` 与 `DropOutcome::Cancelled` 是终止结果，`DropOutcome::terminal_phase()` 给出对应的终止阶段值（`Placed { placement }` 或 `Cancelled`）；机器本身在取消后直接回到 `Idle`，因为取消没有任何需要保留的东西。

## 数据说明

- 单位：毫米（与模型一致）。坐标为 `f64`，类型构造时即校验，因此 `CanvasPoint` / `CanvasSize` / `CanvasRect` 的实例必然有限且在界内。
- 边界常量：`MAX_COORDINATE_MM = 100000.0`，`MIN_SIZE_MM = 0.01`，`MAX_SIZE_MM = 20000.0`，`MIN_SNAP_STEP_MM = 0.001`，`MAX_SNAP_STEP_MM = 1000.0`，`MAX_GUIDES = 64`。
- 校验顺序（决定返回哪个错误，测试已固定）：点先查 x 再查 y；尺寸先查宽再查高；矩形还要检查右边缘与下边缘是否在坐标上限内；`SnapOptions::new` 先查步长，再查参考线条数，再按给定顺序逐条查参考线。
- 结果 id 为 `u64`，由宿主提供，本模块只负责携带，不解释其含义。
- 错误码（`DropError::code`，均为稳定 snake_case，互不重复）：

| 变体 | 代码 | 固定英文消息（不回显输入值） |
|---|---|---|
| `NotFinite` | `not_finite` | a value is not a finite number |
| `CoordinateOutOfRange` | `coordinate_out_of_range` | a coordinate lies outside the accepted range |
| `SizeOutOfRange` | `size_out_of_range` | a size lies outside the accepted range |
| `StepOutOfRange` | `step_out_of_range` | the snapping step lies outside the accepted range |
| `TooManyGuides` | `too_many_guides` | too many guide positions were given |
| `IllegalTransition` | `illegal_transition` | the transition is not allowed in this phase |
| `DragUnsupported` | `drag_unsupported` | the platform cannot drag a result onto the canvas |
| `PageTooSmall` | `page_too_small` | the placement is larger than the page |

## 测试

`apps/tracedraw/src/ai_result_drop.rs` 内的 `#[cfg(test)] mod tests` 共 20 个确定性测试，全部用整数比较（毫米换算成整微米后再比较），不做浮点逐位相等：

1. `a_new_machine_is_idle_and_holds_nothing`：新机器为空闲、无预览、无携带结果，且与 `Default` 一致。
2. `begin_starts_a_drag_with_the_first_preview`：起始预览与携带尺寸正确。
3. `begin_is_refused_while_a_drag_runs_and_after_a_placement`：拖拽中、悬停中、放置后、取消后再次开始均被拒且机器不变；越界预览不启动拖拽。
4. `the_preview_follows_the_pointer`：预览随指针移动（拖拽中与悬停中），携带结果不变；越界指针被拒且原预览保留。
5. `moving_the_pointer_outside_a_drag_is_refused`：空闲、已放置、已取消时移动指针被拒。
6. `entering_and_leaving_a_drop_target`：进入 / 离开目标及全部非法组合。
7. `placing_from_dragging_and_from_hovering`：从拖拽与悬停放置，位置加尺寸正确，预览清空。
8. `placing_outside_a_drag_is_refused`：空闲、已放置、已取消时放置被拒；页面放不下时拖拽保持运行。
9. `reset_acknowledges_a_terminal_phase`：`Placed` 与 `Cancelled` 可回到空闲，空闲与拖拽中被拒。
10. `esc_cancel_leaves_no_residue`：Esc 后回到空闲、预览清空、携带结果 / 尺寸 / 目标均不残留，且与新建机器相等；之后可重新开始拖拽。
11. `snapping_rounds_half_steps_away_from_zero`：整数倍不变、正好半个步长时远离零取整、半个步长两侧、负零。
12. `a_guide_wins_only_when_it_is_nearer_than_the_grid`：更近的参考线生效、一样近时网格优先、太远不生效、两条同样近取第一条。
13. `snapping_refuses_values_outside_the_bounds`：NaN、无穷大、越界坐标被拒；边界值本身可用；吸附结果越界被拒。
14. `the_step_and_the_guides_are_bounded`：步长上下界与非法值、参考线条数上限、非有限与越界参考线、先查步长。
15. `points_sizes_and_rects_are_validated`：点、尺寸、矩形的全部非法输入（含零、负、过小、过大、非有限、右 / 下边缘越界）。
16. `a_placement_is_kept_inside_the_page_moved_into_it_or_refused`：页面内不动、恰好等大可放、越界夹取（尺寸不变且落在页面内）、比页面更大被拒。
17. `placing_snaps_and_keeps_the_result_inside_the_page`：放置时先吸附再夹取。
18. `the_fallback_action_follows_the_platform`：支持拖拽返回 `None`，不支持返回按钮置入；`begin_with` 在不支持时拒绝且不启动拖拽。
19. `error_codes_are_unique_and_the_messages_are_english`：8 个错误码唯一、snake_case、消息为 ASCII 且不含数字（不回显输入）。
20. `extreme_inputs_never_panic_and_stay_bounded`：极端值（含 `f64::MAX`、`f64::MIN`、无穷大、NaN、负零）下构造、吸附、预览与全部迁移均不 panic，结果始终在界内。

注册模块后在仓库根目录运行：

```sh
cargo test -p tracedraw --lib ai_result_drop
cargo build -p tracedraw
cargo clippy --workspace -- -D warnings
```

本地未安装 Rust 工具链，因此本次未运行上述命令：编译、测试、clippy 与 wasm32 构建结果由云端 CI 确认。

## 未接入界面的说明

- 本次没有界面改动：结果卡片的拖拽手势、画布预览绘制、Esc 绑定、放置命令的构造都由后续 PR 接入。
- 本次没有新增语言包键；`DropError` 的消息为固定英文，仅用于日志与测试，界面文案应按 `docs/i18n.md` 另行取键。
- 本次没有改 `docs/features.md` 与 `docs/behavior/`：按项目约定，只有接入界面并有测试或实测支撑后才移动对应行。
- 接入时宿主需要做的事：把结果 id 与尺寸交给 `begin`；指针移动调用 `pointer_moved`；进出放置目标调用 `enter_target` / `leave_target`；松手调用 `place(pointer, page, snap)` 并把返回的 `DropPlacement` 转成一条可撤销命令；Esc 调用 `cancel`；平台不支持拖拽时用 `fallback_action(DragSupport::Unsupported)` 走按钮置入。

## 已知限制

- 只处理轴对齐矩形：预览与放置都不含旋转或缩放，尺寸始终是被拖结果的原尺寸。
- 吸附只作用于放置位置的左上角坐标，不吸附尺寸；参考线按列表顺序处理，不做去重或排序。
- 页面边界按页面矩形处理，不考虑出血、页边距或跨页放置；被拖结果比页面大时直接拒绝，不会缩放。
- 状态机一次只处理一个被拖结果，不支持多选拖拽或多指拖拽。
- `DropPlacement` 只是数据：模块不改动画布，宿主负责把它转成一条可撤销命令。

## 回退步骤

本次只新增两个文件，并在 `apps/tracedraw/src/lib.rs` 增加一行 `mod ai_result_drop;`，未删除或修改任何既有行为。

- 整体回退：`git revert <提交>`。
- 手工回退：删除 `apps/tracedraw/src/ai_result_drop.rs` 与 `docs/fangcun/e108-result-drop.md`，并从 `apps/tracedraw/src/lib.rs` 中删掉 `mod ai_result_drop;` 这一行即可；其余文件无需改动。
