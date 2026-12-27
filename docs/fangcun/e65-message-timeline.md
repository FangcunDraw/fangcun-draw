# E65 助手消息气泡与步骤时间线（Issue #282）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e65-message-timeline`
- 实现：`apps/tracedraw/src/assistant/message_timeline.rs`（纯逻辑，不依赖界面、网络、时钟、线程、进程、环境变量或文件系统）
- 规格来源：Issue #282「助手消息气泡与步骤时间线」与任务书 E65

## 范围与边界

本模块是助手会话视图背后的纯数据模型：消息气泡（谁说的、进展到哪一步、有界的正文）与步骤时间线（每一步的标题、状态、是否可重试）。模块不画界面，不接入面板；助手面板继续使用自己的绘制代码，只通过下面的接口读取本模型。

- 角色 `Role`：`User` / `Assistant` / `System`。
- 消息状态 `MessageStatus`：`Pending` / `Streaming` / `Complete` / `Failed`。
- 步骤状态 `StepStatus`：`Pending` / `Running` / `Done` / `Failed` / `Skipped`。
- `TimelineEntry`：`Message` 气泡或 `Step` 行，均由调用方提供的 `u64` id 寻址。
- `MessageTimeline`：按顺序保存条目，追加新条目，按合法迁移更新状态或重试标志，并回读有界的行给视图。
- `TimelineError`：带稳定 snake_case `code()` 与固定英文说明，说明中不回显 id、状态或正文。

模块不读时钟、不读文件、不发网络请求、不起线程、不读写环境变量或进程信息，wasm32 可编译。非测试代码没有 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也没有任何裸索引（下标访问）；代码与注释为英文，全文没有 em dash。不改文档、不改界面、不新增语言包键。

## 角色与状态表

角色：

| 角色 | `code()` | 含义 |
|---|---|---|
| `User` | `user` | 用户输入的消息 |
| `Assistant` | `assistant` | 助手产生的消息 |
| `System` | `system` | 与会话并列显示的系统提示 |

消息状态：

| 状态 | `code()` | 含义 | 是否终止 |
|---|---|---|---|
| `Pending` | `pending` | 已接受，尚无内容 | 否 |
| `Streaming` | `streaming` | 正文正在到达 | 否 |
| `Complete` | `complete` | 回答完成 | 是 |
| `Failed` | `failed` | 回答失败 | 是 |

步骤状态：

| 状态 | `code()` | 含义 | 是否终止 |
|---|---|---|---|
| `Pending` | `pending` | 尚未开始 | 否 |
| `Running` | `running` | 正在运行 | 否 |
| `Done` | `done` | 已完成 | 是 |
| `Failed` | `failed` | 已失败 | 是 |
| `Skipped` | `skipped` | 有意跳过 | 是 |

## 状态迁移表

消息状态迁移（`MessageStatus::can_transition_to`）：

| 当前 \ 目标 | `Pending` | `Streaming` | `Complete` | `Failed` |
|---|---|---|---|---|
| `Pending` | 允许（原地不动） | 允许 | 允许 | 允许 |
| `Streaming` | 拒绝 | 允许（原地不动） | 允许 | 允许 |
| `Complete` | 拒绝 | 拒绝 | 允许（原地不动） | 拒绝 |
| `Failed` | 拒绝 | 拒绝 | 拒绝 | 允许（原地不动） |

步骤状态迁移（`StepStatus::can_transition_to`）：

| 当前 \ 目标 | `Pending` | `Running` | `Done` | `Failed` | `Skipped` |
|---|---|---|---|---|---|
| `Pending` | 允许（原地不动） | 允许 | 允许 | 允许 | 允许 |
| `Running` | 拒绝 | 允许（原地不动） | 允许 | 允许 | 允许 |
| `Done` | 拒绝 | 拒绝 | 允许（原地不动） | 拒绝 | 拒绝 |
| `Failed` | 拒绝 | 拒绝 | 拒绝 | 允许（原地不动） | 拒绝 |
| `Skipped` | 拒绝 | 拒绝 | 拒绝 | 拒绝 | 允许（原地不动） |

规则说明：

- 重复设置同一个状态视为幂等的空操作并返回 `Ok(())`，因此流式回答每来一个分片都可以再次置为 `Streaming`。
- 从终止状态迁移到任何其他状态一律拒绝，返回 `TimelineError::IllegalTransition`，且条目的状态保持不变。
- 拒绝的迁移不改变任何字段，也不影响 `error_count`。

## 行与文本边界

- `MAX_TEXT_CHARS = 280`：消息正文与步骤标题在追加时按字符数（不是字节数）截断到最多 280 个字符，且在字符边界处截断，不 panic、不切碎多字节字符。超长输入被截短时把 `truncated` 置为 `true`。
- `MAX_ROWS = 512`：时间线最多保留 512 行。追加使条目数超过 512 时，丢弃最旧的一条并把 `truncated` 置为 `true`；因此 `len()` 永远不超过 `MAX_ROWS`。正好等于 512 时不丢弃，此时 `truncated` 不因行数而改变。
- `truncated()`：当正文或标题在 `MAX_TEXT_CHARS` 处被截短，或最旧的若干行在 `MAX_ROWS` 处被丢弃时返回 `true`，否则 `false`。
- `error_count()`：当前处于失败状态的条目数，即状态为 `Failed` 的消息数与状态为 `Failed` 的步骤数之和；`Skipped`、`Done`、`Complete` 等不计入。
- `rows()`：按从旧到新顺序返回至多 `MAX_ROWS` 行，每行为 `(index, kind, status_code, title)`。`index` 是当前存储位置（从 0 开始），`kind` 为 `message` 或 `step`，`status_code` 为该条目状态的 `code()`，`title` 为有界的消息正文或步骤标题。

## 接口

```rust
use crate::assistant::message_timeline::{
    MessageStatus, MessageTimeline, Role, StepStatus, TimelineError, MAX_ROWS, MAX_TEXT_CHARS,
};

let mut timeline = MessageTimeline::new();

// 追加消息气泡与步骤，id 由调用方给出。
timeline.append_message(1, Role::User, MessageStatus::Pending, "你好")?;
timeline.append_step(2, "读取选区", StepStatus::Pending, false)?;

// 按合法迁移更新状态，非法迁移返回 IllegalTransition 且不改动。
timeline.update_message_status(1, MessageStatus::Streaming)?;
timeline.update_message_status(1, MessageStatus::Complete)?;
timeline.update_step_status(2, StepStatus::Running)?;
timeline.update_step_status(2, StepStatus::Done)?;

// 设置步骤的重试标志。
timeline.mark_retryable(2, true)?;

// 只读查询。
let rows = timeline.rows();        // Vec<(usize, &'static str, &'static str, &str)>
let cut = timeline.truncated();    // bool
let errors = timeline.error_count(); // usize
let empty = timeline.is_empty();   // bool
let count = timeline.len();        // usize
```

- `append_message(id, role, status, text) -> Result<(), TimelineError>`：id 已存在时返回 `DuplicateId`。
- `append_step(id, title, status, retryable) -> Result<(), TimelineError>`：id 已存在时返回 `DuplicateId`。
- `update_message_status(id, status) -> Result<(), TimelineError>`：缺失 id 返回 `UnknownId`，步骤 id 返回 `WrongKind`，非法迁移返回 `IllegalTransition`。
- `update_step_status(id, status) -> Result<(), TimelineError>`：缺失 id 返回 `UnknownId`，消息 id 返回 `WrongKind`，非法迁移返回 `IllegalTransition`。
- `mark_retryable(id, retryable) -> Result<(), TimelineError>`：缺失 id 返回 `UnknownId`，消息 id 返回 `WrongKind`。
- `rows()`、`truncated()`、`error_count()`、`is_empty()`、`len()` 为只读查询；`new()` 与 `Default` 等价，得到空时间线。

## 错误码

`TimelineError` 实现 `Display` 与 `std::error::Error`，每个变体的 `code()` 稳定且唯一，`Display` 为固定英文句子，不回显 id、状态或正文。

| 变体 | `code()` | `Display` 固定文本 |
|---|---|---|
| `DuplicateId` | `duplicate_id` | an entry with this id already exists |
| `UnknownId` | `unknown_id` | no entry has this id |
| `WrongKind` | `wrong_kind` | the entry is not of the requested kind |
| `IllegalTransition` | `illegal_transition` | the requested status change is not allowed from the current status |

## 测试（`assistant::message_timeline::tests`，共 14 项）

| 测试 | 覆盖点 |
|---|---|
| `error_codes_are_unique_and_stable` | 四个错误码非空、为小写加下划线、互不相同且取值固定 |
| `role_and_status_codes_are_stable` | 角色、消息状态、步骤状态的 `code()` 取值固定 |
| `appending_keeps_order_length_and_kind` | 追加后顺序、`len`、`is_empty`、`rows` 的 kind 与 title 正确 |
| `messages_follow_the_legal_transitions` | 消息 `Pending` 到 `Streaming` 到 `Complete`，以及 `Pending` 直达 `Failed` |
| `steps_follow_the_legal_transitions` | 步骤 `Pending` 到 `Running` 到 `Done`、`Pending` 到 `Skipped`、`Running` 到 `Failed` |
| `terminal_states_refuse_further_changes` | `Complete` 消息与 `Done`/`Failed`/`Skipped` 步骤拒绝离开终止态，同状态幂等 |
| `retry_flag_is_stored_and_toggled` | `mark_retryable` 存取与清除，消息 id 返回 `WrongKind`，缺失 id 返回 `UnknownId` |
| `rows_are_bounded_and_truncated` | 超出 `MAX_ROWS` 后 `len` 封顶、`truncated` 置位、最旧行被丢弃、`rows` 行数封顶 |
| `error_count_tracks_failed_entries` | 只有 `Failed` 消息与 `Failed` 步骤计入，拒绝的迁移不增加错误数 |
| `duplicate_and_unknown_ids_are_rejected` | 重复 id 追加返回 `DuplicateId`，缺失 id 更新返回 `UnknownId`，拒绝后条目不增 |
| `wrong_kind_operations_are_rejected` | 对步骤用 `update_message_status`、对消息用 `update_step_status` 返回 `WrongKind` 且不改动 |
| `text_is_bounded_to_max_chars` | ASCII 与中文超长文本按字符截断到 `MAX_TEXT_CHARS`，短文本不截断不置位 |
| `display_and_error_trait_are_fixed_and_value_free` | 各变体 `Display` 等于固定文本、可装箱为 `dyn Error`、文本不含数字 |
| `extreme_inputs_do_not_panic` | 空正文与空标题、超长文本、远超上限的大量追加均不 panic 且保持有界 |

所有用例都在模块内完成，不读文件、不访问网络、不读时钟、不使用线程。

## 接入方式

在 `apps/tracedraw/src/assistant/mod.rs` 的模块声明区加入一行，位于 `pub mod intent;` 之后：

```rust
pub mod message_timeline;
```

模块声明区其余内容与之后的 `#[cfg(test)] mod tests` 不做改动。注册后运行：

```sh
cargo test -p tracedraw --lib assistant::message_timeline
cargo clippy --workspace --tests
```

宿主接入时的建议（本任务不做界面接入）：会话开始时 `MessageTimeline::new()`；收到用户输入时 `append_message` 一条 `Role::User` 的 `Complete` 消息；助手开始回答时 `append_message` 一条 `Role::Assistant` 的 `Pending` 消息，每个分片 `update_message_status` 到 `Streaming`，结束时到 `Complete` 或 `Failed`；每个工具步骤 `append_step` 并在其生命周期内 `update_step_status`，失败时 `mark_retryable(true)`。视图只读 `rows()`、`truncated()`、`error_count()`，据此绘制气泡与步骤行。

## CI 说明

本机没有 Rust 工具链（无 `cargo` / `rustfmt` / `clippy`），未运行 `cargo`。因此：

- 已验证：逐行按编译器视角复核了类型、方法名与借用（`&mut` 调用按值 `can_transition_to` 依赖 `Copy`；`rows()` 返回的 `&str` 借用 `&self`）；确认非测试代码不含 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!` 与裸索引；确认全文件为 ASCII、无 em dash。
- 待 CI 确认：真实 `cargo test` 运行结果、`cargo clippy --workspace --tests` 在固定工具链 `1.97.0` 上以 `-D warnings` 通过、`cargo fmt` 差异、以及 wasm32 编译。CI 若报格式或告警差异，按仓库既有风格修正后重跑。
- 未实现：助手面板的实际绘制与入口接入、任何语言包文案（本任务只交付纯逻辑与文档）。

## 可回退方法

本任务只新增两个文件（`message_timeline.rs` 与本文档），并在 `apps/tracedraw/src/assistant/mod.rs` 增加一行 `pub mod message_timeline;`。回退时删除这两个文件并移除该行即可恢复原状，不涉及任何既有逻辑或既有测试。
