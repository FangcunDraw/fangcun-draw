# E65 助手消息气泡与步骤时间线（Issue #282）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e65-message-timeline`
- 实现：`apps/tracedraw/src/assistant/message_timeline.rs`（纯逻辑，不依赖界面、网络、时钟、线程、进程、环境变量或文件系统）
- 规格来源：Issue #282「助手消息气泡与步骤时间线」与任务书 E65

## 范围与边界

本模块是助手会话视图背后的纯数据模型：消息气泡（谁说的、进展到哪一步、有界的正文）与步骤时间线（每一步的标题、状态、是否可重试）。主指令框使用该模型生成有界的消息和步骤，再由助手面板负责绘制。

- 角色 `Role`：`User` / `Assistant` / `System`。
- 消息状态 `MessageStatus`：`Pending` / `Streaming` / `Complete` / `Failed`。
- 步骤状态 `StepStatus`：`Pending` / `Running` / `Done` / `Failed` / `Skipped`。
- `TimelineEntry`：`Message` 气泡或 `Step` 行，均由调用方提供的 `u64` id 寻址。
- `MessageTimeline`：按顺序保存条目，追加新条目，按合法迁移更新状态或重试标志，并回读有界的行给视图。
- `TimelineError`：带稳定 snake_case `code()` 与固定英文说明，说明中不回显 id、状态或正文。

模块不读时钟、不读文件、不发网络请求、不起线程、不读写环境变量或进程信息，wasm32 可编译。非测试代码没有 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也没有任何裸索引（下标访问）；代码与注释为英文，全文没有 em dash。计时、界面与翻译在模型外完成。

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

## 主指令框接入

- 在方寸助手的指令框输入“上移 3 毫米再右移 2 毫米”并提交。输入框下方显示本地用户和助手气泡，
  时间线按预览的动作顺序编号，突出显示首个待确认步骤。此时原稿未变。
- `assistant/panel_input/conversation.rs` 监听提交、澄清选择、应用和取消。调用 `entries()`
  可按顺序读取带角色和状态的行。`ui/assistant_docker/timeline.rs` 将其绘制为气泡和步骤卡。
  操作仍由原预览的应用、取消入口执行，时间线只读，不重放指令。
- 预览时读取当前选中的实际步骤。取消或被新预览替代后标为跳过，失效和失败不标成功。
  应用按实际提交的动作记录结果。批量操作原子提交，若某一步失败，其他回滚或未执行动作标为跳过。
  以单调时钟分别测量指令处理和整批执行时间，不把用户查看预览所花的时间计入执行。
- 消息默认显示最新一轮，展开可查看更早消息。只在内存中保留至多 6 轮，优先保留待确认预览。
  长输入的展开正文取自原始模板，最多保留输入框上限的 2048 个字符，不记录变量展开后的文件信息。
  切换绘图时随面板目标清理。不会写入最近操作、配置或服务请求。

## 验证方法

- `cargo test -p tracedraw --lib assistant::message_timeline` 运行模型测试。
- `cargo test -p tracedraw --lib assistant::panel_input` 与
  `cargo test -p tracedraw --lib ui::assistant_docker` 覆盖原指令、应用、历史、时间线和渲染回归。
  `ui_pr374_shots` 检查 180、220、280、320、340 点宽度下的角色、当前步骤、顺序、实际应用及取消，
  其余时间线测试检查长消息换行和展开收起、无效指令保留待确认预览、失效和跨文档清理。
- 手动复核可在 100% 和 150% 缩放下输入上述虚构指令，检查应用前后和整批撤销，
  另输入长文本检查展开和收起。离线渲染不涉及外部服务，也不能代替实机窗口验收。

## 可回退方法

撤销本 PR 的合并提交即可。没有新增持久化字段，无需迁移文件。
