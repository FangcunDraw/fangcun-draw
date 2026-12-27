# E55 面板动画（Issue #272）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e55-panel-animation`
- 实现：`apps/tracedraw/src/panel_animation.rs`（纯逻辑，不依赖界面、渲染、网络、时钟、线程或文件系统，wasm32 安全）
- 规格来源：Issue #272「面板动画」与任务书

## 范围与边界

本模块把「面板区段折叠与展开」以及「面板切换」统一成一段短的过渡动画，只负责
纯逻辑：从一段起始开合度缓动到目标开合度，给出线性进度、缓动后的开合度、是否
仍在运行、目标状态，以及在需要时立即完成。

- 时间一律由调用方以「已过毫秒」传入，模块内部不读时钟，不使用 `std::fs`、
  `std::env`、`std::process`、`SystemTime::now`、`Instant`、网络或线程。
- 非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，
  也不对用户或文件数据做裸索引。
- 界面入口位于 `ui/panel_motion.rs`。面板切换与属性、对象树共用模型，新增选项同步 24 份语言表。

## 时长与缓动

| 常量 | 值 | 说明 |
|---|---|---|
| `DURATION_MS` | `150` | 一段过渡的时长（毫秒），落在 120 到 180 的区间内 |
| `EASING` | `"cubic_ease_out"` | 缓动曲线代号，指向三次 ease-out |
| `MAX_TRACKED` | `8` | 预期同时运行的面板过渡数量上限（给宿主的提示，非强制） |

缓动函数 `ease(progress) = 1 - (1 - p)^3`：

- 先把 `progress` 夹到 0.0 到 1.0，结果恒在 0.0 到 1.0 之间且确定：
  `ease(0.0) = 0.0`，`ease(1.0) = 1.0`，中点 `ease(0.5) = 0.875`，全程单调不减。
- NaN 视为 0.0；正无穷夹到 1.0，负无穷夹到 0.0。

## 生效模式与 reduce-motion / 高对比度

`MotionMode` 有三种，各带稳定 snake_case `code()`：

| 模式 | `code()` | 行为 |
|---|---|---|
| `Full` | `full` | 播放完整 `DURATION_MS` 过渡 |
| `Reduced` | `reduced` | 请求当帧立即完成（减少动态效果设置时使用） |
| `Instant` | `instant` | 请求当帧立即完成（测试或显式关闭动画时使用） |

在 `Reduced`、`Instant` 模式下，`expand` / `collapse` / `toggle` 一经请求即到达
终点：`progress` 立刻返回 1.0，`is_running` 立刻为 false，开合度为目标值。
宿主据此尊重系统的「减少动态效果」或「高对比度」设置，以及测试或关闭动画的模式，
无需在界面层另加分支。`MotionMode::parse` 只接受 `full`、`reduced`、`instant`，
其他文本返回 `UnknownMode`，且不回显输入文本。

## 快速切换规则

每次 `expand`、`collapse`、`toggle` 都从「调用那一刻的当前开合度」新开一段，
而不是从记忆中的端点重来：

- 过渡中途 `toggle` 会从当前开合度反向后继续，呈现值不跳变，恒在 0.0 到 1.0 之内。
- 连续 N 次快速 `toggle` 后停在按奇偶性正确的目标上：从某状态翻转奇数次则相反，
  翻转偶数次则回到原目标。
- 因为新的起点来自夹过界的当前开合度、终点恒为 0.0 或 1.0，任何时刻都不会出现
  负值或大于 1 的开合度。

## 布局稳定性

`layout_visible(now_ms, threshold)` 报告某时刻面板是否应参与布局：开合度严格大于
阈值时为可见。默认阈值 `0.0` 表示「只要显示了一部分就可见、完全收起即隐藏」。
界面直接按最终状态排列控件。过渡仅旋转箭头、改变绘制透明度，不改变点击范围或滚动区域。

## 接口

| 项 | 说明 |
|---|---|
| `DURATION_MS` | 过渡时长（毫秒），`150` |
| `EASING` | 缓动代号 `cubic_ease_out` |
| `MAX_TRACKED` | 同时过渡的预期上限，`8` |
| `ease(progress: f64) -> f64` | 三次 ease-out，输入输出都夹到 0.0 到 1.0，确定 |
| `MotionMode` | `Full`、`Reduced`、`Instant`；`ALL`、`code()`、`parse(&str)` |
| `PanelAnimation` | 单个面板的开合过渡本体，见下 |
| `PanelAnimation::at_rest(expanded)` | 静止状态：完全展开或完全收起，不在运行 |
| `PanelAnimation::with_from_to(from, to, expanded, start_ms, mode)` | 带显式起止开合度的构造，校验两者都在 0.0 到 1.0 |
| `expand(start_ms, mode)` | 向完全展开过渡 |
| `collapse(start_ms, mode)` | 向完全收起过渡 |
| `toggle(start_ms, mode)` | 翻转目标，从当前开合度反向 |
| `progress(now_ms) -> f64` | 当前段线性进度，0.0 到 1.0，夹到区间内，时间上单调不减至完成 |
| `openness(now_ms) -> f64` | 起始开合度加上缓动后的变化量，恒在 0.0 到 1.0 |
| `is_running(now_ms) -> bool` | 是否仍有定时运动；`Reduced`、`Instant` 恒为 false |
| `target() -> bool` | 目标是展开还是收起，快速切换后为奇偶正确的目标 |
| `finish()` | 立即跳到终点状态 |
| `layout_visible(now_ms, threshold) -> bool` | 该时刻是否应参与布局 |
| `AnimationError` | 非法输入的拒绝原因；`code()`、英文 `Display`、`std::error::Error` |

`PanelAnimation` 的 `from`、`to` 恒在 0.0 到 1.0：外部只能经 `with_from_to` 传入
开合度（会被校验），而各变更方法从当前开合度推导起点，必然合法。

## 错误码

`AnimationError` 的稳定短码与英文说明（固定文本，不回显任何输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `FromNotFinite` | `from_not_finite` | `the start openness is not a finite number` |
| `ToNotFinite` | `to_not_finite` | `the target openness is not a finite number` |
| `FromOutOfRange` | `from_out_of_range` | `the start openness is outside 0.0 to 1.0` |
| `ToOutOfRange` | `to_out_of_range` | `the target openness is outside 0.0 to 1.0` |
| `UnknownMode` | `unknown_mode` | `the motion mode text is not known` |

## 测试

`panel_animation::tests` 共 15 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `constants_are_within_expected_ranges` | `DURATION_MS` 在 120 到 180；`EASING` 非空；`MAX_TRACKED` 至少为 1 |
| `ease_endpoints_and_monotonic_midpoint` | 端点 0/1、中点 0.875、越界与 NaN/无穷的夹取、全程单调不减 |
| `expand_reaches_one_and_stops` | 展开在 `DURATION_MS` 到达 1.0、之后不再运行、目标为展开 |
| `collapse_reaches_zero` | 收起到 0.0、之后不再运行、目标为收起 |
| `reduced_and_instant_complete_immediately` | 两种即时模式请求当帧即完成：进度 1、开合度到端点、不在运行 |
| `rapid_toggles_end_at_parity_target` | 偶数次切换回到收起、奇数次到展开，每步开合度都在 0.0 到 1.0 |
| `progress_is_monotonic_over_samples` | 进度在多个采样点单调不减且恒在 0.0 到 1.0 |
| `restart_from_current_value_does_not_jump` | 中途反向从当前值起算，呈现值不跳变，之后正确到端点 |
| `progress_clamps_before_start_and_after_end` | 开始前进度为 0、结束后进度为 1 |
| `invalid_from_to_are_refused` | NaN、无穷、-1、2 的起止开合度被拒，边界 0/1 通过 |
| `motion_mode_codes_and_parse` | 三种模式短码、`ALL` 长度、`parse` 往返与未知文本拒绝 |
| `error_codes_are_unique` | 五个错误短码唯一且非空 |
| `error_display_and_trait_object` | `Display` 文本正确；可作为 `std::error::Error` 放入 `Box<dyn Error>` |
| `finish_jumps_to_target` | `finish` 立即到终点且不再运行 |
| `extreme_elapsed_never_panics` | 时间为 0 与 `u64::MAX` 时不 panic，开合度恒在 0.0 到 1.0 |

## 界面与验证

面板切换按面板槽跟踪，属性分区与对象树按各自的控件标识跟踪。首次绘制直接呈现最终状态。
在选项中勾选“减少面板动效”后，或系统启用减少动效、高对比度时，立刻结束过渡。
系统偏好随原有轮询刷新。无法读取时仍可在应用内关闭动效。测试环境默认不播放过渡。

`cargo test -p tracedraw --lib -- panel_animation:: panel_motion:: ui_pr353_shots --test-threads=1`
覆盖模型、180 像素窄框、反向切换与动效关闭。可设置 `FANGCUN_SHOTS` 输出选项预览。
各系统原生辅助功能开关仍需分别手动验收。回退时撤销本次合并提交。
