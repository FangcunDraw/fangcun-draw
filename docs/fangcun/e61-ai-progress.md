# E61 AI 生图进度状态机（Issue #278）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e61-ai-progress`
- 实现：`apps/tracedraw/src/ai_progress.rs`（纯逻辑，不依赖界面、网络、时钟、线程、文件系统或环境变量，wasm32 安全）
- 规格来源：Issue #278「AI 生图进度」与任务书

## 范围与边界

本模块是 AI 图像生成的进度状态机：一次生成分若干轮，每轮产出固定数量的结果。模块只记录
「做了几个、还剩几个、当前处在第几轮第几个、是否仍在进行、以何种状态结束」，不涉及界面、
网络、时钟与线程；失败原因按字符边界截断到固定上限，调用方不会存入无界文本。

本次仅新增一个纯逻辑模块、`lib.rs` 中的一行 `mod ai_progress;` 声明与本文档，不改动 AI 面板、
不新增语言包键、不加截图。界面接入见文末「界面接入计划」。

- `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、网络与线程一律不用。
- 非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不对数据做裸索引。
- 代码与注释为英文，无 em dash；`#![allow(dead_code)]` 保证未接界面时也不产生告警。

## 状态表 `ProgressState`

| 状态 | `code()` | 含义 |
|---|---|---|
| `Queued` | `queued` | 已创建，尚未开始 |
| `Running` | `running` | 已开始，正在记录结果 |
| `Done` | `done` | 全部结果完成 |
| `Failed` | `failed` | 某结果失败，运行停止 |
| `Cancelled` | `cancelled` | 用户在排队或进行中取消 |

## 状态转移表

新运行一律以 `Queued` 开始。下表列出每个动作在各状态下的效果，`true` 表示发生转移，
`false` 表示不改动且返回 `false`。

| 动作 | 源状态 | 结果状态 | 返回 |
|---|---|---|---|
| `new(config)` | 无 | `Queued` | 新建 |
| `start()` | `Queued` | `Running` | `true` |
| `start()` | `Running` / `Done` / `Failed` / `Cancelled` | 不变 | `false` |
| `record_success()` | `Running` 且未满 | `Running` | `true` |
| `record_success()` | `Running` 且达到总数 | `Done` | `true` |
| `record_success()` | 其它状态 | 不变 | `false` |
| `record_failure(reason)` | `Running` | `Failed` | `true` |
| `record_failure(reason)` | 其它状态 | 不变 | `false` |
| `cancel()` | `Queued` / `Running` | `Cancelled` | `true` |
| `cancel()` | `Done` / `Failed` / `Cancelled` | 不变 | `false` |

关键规则：

- 重复 `start` 是幂等空操作，第二次返回 `false`，状态保持 `Running`。
- 失败保留已完成计数，运行以 `Failed` 停止，不再推进。
- 运行进入终态（`Done` / `Failed` / `Cancelled`）后不再记录任何结果，相关调用返回 `false` 且不改动。
- `cancel` 只能从 `Queued` 或 `Running` 发起。

## 配置与边界 `ProgressConfig`

`ProgressConfig { rounds, per_round }` 描述计划：`rounds` 轮，每轮 `per_round` 个结果。

- `ProgressConfig::new(rounds, per_round) -> Result<ProgressConfig, ProgressError>`：`rounds` 与
  `per_round` 都必须 `>= 1` 且不超过上限，否则返回对应的 `ProgressError`，即「非法配置被拒绝」。
- `total()` 返回 `rounds * per_round`，用饱和乘法 `saturating_mul`，绝不回绕。
- 访问器：`rounds()`、`per_round()`。

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_ROUNDS` | `64` | 轮数上限 |
| `MAX_PER_ROUND` | `16` | 每轮结果数上限 |
| `MAX_REASON_CHARS` | `240` | 失败原因字符上限 |

由于两个边界乘积不超过 `64 * 16 = 1024`，`total()` 恒为正且远小于 `u32` 上限；饱和乘法只是防御。

## 计数与进度

| 方法 | 说明 |
|---|---|
| `completed()` | 已完成结果数 |
| `remaining()` | 剩余结果数，`total - completed`，`saturating_sub` 不会为负 |
| `total()` | 计划结果总数 |
| `current_round()` | 当前结果所在轮次（1 基）；运行结束后停在最后一轮 |
| `current_index_in_round()` | 当前结果在轮内的序号（1 基）；运行结束后停在最后一条 |
| `fraction()` | 完成比例 `completed / total`，夹在 `0.0` 到 `1.0` |

`current_round` 与 `current_index_in_round` 基于「下一条待完成结果的 0 基下标」，并在运行结束时
钉在最后一条（`total - 1`），因此除法与取模始终落在有效范围，不会越界。例如 2 轮每轮 3 条时：
完成 0 条为第 1 轮第 1 条，完成 3 条为第 2 轮第 1 条，全部 6 条完成为第 2 轮第 3 条。

## 记录规则

- `record_success()`：仅在 `Running` 下有效。完成数加一；达到总数即置为 `Done`。
- `record_failure(reason: &str)`：仅在 `Running` 下有效。保留完成数，记住按 `MAX_REASON_CHARS`
  截断的原因，置为 `Failed`。
- 二者在非 `Running` 状态（含所有终态与 `Queued`）一律返回 `false` 且不改动，即「终态后不再记录」。
- `reason: Option<&str>` 返回已截断的失败原因。

## 接口

| 项 | 说明 |
|---|---|
| `ProgressConfig` | 计划；`new`、`rounds`、`per_round`、`total` |
| `ProgressState` | 五态；`code()` |
| `Progress` | 状态机本体；`new`、`start`、`record_success`、`record_failure`、`cancel`、`completed`、`remaining`、`total`、`current_round`、`current_index_in_round`、`is_busy`、`is_terminal`、`can_retry`、`fraction`、`status_code`、`state`、`config`、`reason` |
| `ProgressError` | 非法配置拒绝原因；`code()`、英文 `Display`、`std::error::Error` |

- `is_busy()`：`Queued` 或 `Running`，即非终态。
- `is_terminal()`：`Done`、`Failed` 或 `Cancelled`。
- `can_retry()`：`Failed` 或 `Cancelled` 可重试；`Done` 无需重试；空闲态未结束。
- `status_code()`：等价于当前 `ProgressState::code()`。

## 错误码 `ProgressError`

稳定短码与英文固定说明（不回显任何输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `ZeroRounds` | `zero_rounds` | `the round count must be at least one` |
| `RoundsTooLarge` | `rounds_too_large` | `the round count is above the limit` |
| `ZeroPerRound` | `zero_per_round` | `the results per round must be at least one` |
| `PerRoundTooLarge` | `per_round_too_large` | `the results per round is above the limit` |

四个短码唯一且非空，`Display` 文本固定，可作为 `std::error::Error` 使用。

## 测试

`ai_progress::tests` 共 13 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `config_validation` | 合法配置的访问器与 `total`；四类拒绝；边界含 `MAX_*` 与 `1` |
| `new_is_queued` | 新运行为 `Queued`；完成 0、剩余为总数、`busy`、非终态、不可重试、比例 0、初始轮次序号 |
| `start_runs_only_once` | 开始前记录无效；`start` 生效；第二次 `start` 返回 `false` 且保持 `Running` |
| `record_success_crosses_rounds` | 跨轮边界的完成数、轮次与轮内序号、剩余数 |
| `success_reaches_done` | 满额置 `Done`；完成等于总数、剩余 0、比例 1；终态后不再记录；位置停在末条 |
| `failure_is_terminal_and_retryable` | 失败保留完成数、置 `Failed`、`can_retry`；终态后拒绝记录 |
| `failure_reason_is_bounded` | 超长原因截断到 `MAX_REASON_CHARS` |
| `cancel_from_queued_and_running` | 从 `Queued` 与 `Running` 取消；重复取消无效；`Done` 不可取消 |
| `fraction_zero_partial_and_full` | 比例 0、四分之一、二分之一、四分之三、1 |
| `state_codes_are_unique_and_stable` | 五态短码固定、非空且唯一 |
| `error_codes_are_unique_and_non_empty` | 四个错误短码唯一且非空 |
| `error_display_and_error_trait` | `Display` 文本正确；可作为 `std::error::Error` |
| `max_config_never_panics` | 最大配置下跑完全程不 panic，超额记录被拒，位置落在最后一轮末条 |

## 界面接入计划

后续 PR 由 AI 生图面板驱动本状态机（本次不改面板）：

- 面板在收到生成请求时用 `ProgressConfig::new(轮数, 每轮数)` 建计划，非法配置在此处按 `ProgressError`
  给出提示，不发请求。
- 每收到一条成功结果调用 `record_success`，收到失败结果调用 `record_failure(受限原因)`，
  按 `completed()` / `remaining()` / `current_round()` / `current_index_in_round()` / `fraction()`
  绘制进度条与轮次说明；取消按钮调用 `cancel`。
- 终态时按 `status_code()` 显示 `done` / `failed` / `cancelled`，`can_retry()` 决定是否给出重试入口。
- 语言包键与实机截图随界面 PR 一并补齐，本模块不含任何面向用户的字面量。

## CI 说明

本机无 Rust 工具链，未在本地执行 `cargo`。云端 CI 在固定工具链 1.97.0 上运行
`cargo test --workspace` 与 `cargo clippy --workspace -D warnings`，本模块已按此约束书写：
纯逻辑无外部依赖、无告警隐患、测试全绿后即可合并。

## 回退

撤销本 PR 的合并提交即可。无需迁移配置、修改服务或清理数据。
