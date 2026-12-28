# E172 未保存更改保护（决策层）

未保存更改保护在关闭文档、关闭窗口、退出程序，或在有未保存更改时打开/新建另一个文档时决定是否弹出保护框，并给出 Save / Discard / Cancel 三个选择的处理结果。本任务的成果只包含决策层：

- 新模块 `apps/tracedraw/src/unsaved_changes_guard.rs`。
- 在 `apps/tracedraw/src/lib.rs` 增加一行 `mod unsaved_changes_guard;`（按字母序放在 `mod ui;` 与 `mod updates;` 之间）。
- 本文档 `docs/fangcun/e172-unsaved-changes-guard.md`。

语言包与截图由后续 PR 负责，本分支不做，也不改 `docs/features.md`。

## 目标与范围

目标：为“可被未保存更改打断”的关闭动作提供纯逻辑的判断与选择结果，包括：

- 是否需要保护（干净文档不保护；崩溃恢复路径不弹第二个框）。
- 三个选项及其结果动作（保存后关闭、不保存关闭、取消关闭）。
- 保存失败时中止关闭并保持对话框打开，允许重试或取消。
- 键盘与焦点规则（Esc 恒为取消，初始焦点在安全项 Cancel，焦点默认移动不会落到破坏性选项）。
- 显式状态机（idle / prompting / resolving / done），非法转移被拒绝且不改变状态。
- 提示框幂等（同一触发重复请求返回同一个提示框）。
- 一切有界（同一时刻最多一个提示框，标题与详情有长度上限，拒绝控制字符，错误不回显输入）。

范围：模块只做决策与报告，纯逻辑；无界面、无文件系统、无环境变量、无进程、无时钟、无线程、无网络，可编译到 wasm32。它不保存任何文件，只决定并说明。

非目标（明确不做）：

- 不弹窗、不渲染、不实现语言包与截图。
- 不修改 `documents.rs`（`close_active_document` / `close_all_documents` / `request_exit` / `after_close_question`）。
- 不修改 `system_quit.rs`、`recovery.rs`、`dialog_model.rs` 的现有行为。
- 不新增 `Command` 变体，不改变现有文件。

## 模块边界与分工

本项目已有通用对话框骨架 `dialog_model.rs`、关闭流程 `documents.rs`、系统退出 `system_quit.rs`、崩溃恢复 `recovery.rs`。本模块是这些之上的“决策层”，不是第二套对话框骨架，也不复制关闭流程。

| 关注点 | 负责方 | 说明 |
|---|---|---|
| 是否需要保护、选什么、结果动作 | 本模块 `unsaved_changes_guard.rs` | 纯逻辑，给出 `GuardDecision`、`Prompt` 数据、`CloseAction` |
| 对话框外观、按钮布局、绘制 | 宿主，可复用 `dialog_model.rs` 或 `ui/chrome` | 用本模块的 `Prompt` 数据填充界面 |
| 真正保存文件 | 宿主（`saving.rs` 的保存路径） | 本模块只接收“保存是否成功”这一个布尔结果 |
| 关闭、退出、恢复的具体执行 | `documents.rs`、`system_quit.rs`、`recovery.rs` | 依 `CloseAction` 执行 |
| 崩溃恢复去重 | `recovery.rs` + 本模块的 `crash_recovery` 入参 | 恢复路径传 `crash_recovery = true`，不再弹框 |

分工要点：

- 与 `dialog_model.rs`：共享“安全默认焦点（Cancel）”“Esc 恒为 Cancel”的设计取向；本模块把初始焦点、键位映射作为数据暴露，宿主不必自行推导。二者互不依赖。
- 与 `documents.rs`：现有 `after_close_question(closed: bool)` 等仍是执行者；本模块提供判断与动作，不替换它们。
- 与 `system_quit.rs`：系统退出前可先调 `decide(...)`，为 `Prompt` 时交由关闭流程弹框，为 `RecoveryNoPrompt` 时不弹框。
- 与 `recovery.rs`：恢复流程本身已处理被恢复的文档；本模块明确以 `GuardDecision::RecoveryNoPrompt` 表示“恢复路径不再弹第二个框”。

## 公开接口

常量：

| 名称 | 值 | 说明 |
|---|---|---|
| `MAX_TITLE_CHARS` | `80` | 标题保留的最大字符数 |
| `MAX_DETAIL_CHARS` | `2000` | 详情保留的最大字符数 |
| `INITIAL_FOCUS` | `Choice::Cancel` | 初始焦点，安全项 |

自由函数：

- `decide(has_unsaved: bool, trigger: Trigger, crash_recovery: bool) -> GuardDecision`：给定是否有未保存更改、触发来源、是否处于崩溃恢复，返回 `Proceed`、`Prompt { trigger }` 或 `RecoveryNoPrompt`。

枚举：

- `Trigger`：`CloseDocument`、`CloseWindow`、`QuitApplication`、`OpenDocument`、`NewDocument`；`ALL: [Trigger; 5]`；`id()`、`from_id()`。
- `GuardDecision`：`Proceed`、`Prompt { trigger }`、`RecoveryNoPrompt`；`code()`、`raises_prompt()`、`trigger()`。
- `Choice`：`Save`、`Discard`、`Cancel`；`ALL: [Choice; 3]`；`id()`、`label_key()`、`from_id()`、`is_destructive()`、`action()`。
- `CloseAction`：`ProceedAfterSave`、`ProceedWithoutSaving`、`Abort`；`code()`、`proceeds()`。
- `PromptKey`：`Escape`、`Enter`。
- `GuardState`：`Idle`、`Prompting { trigger }`、`Resolving { trigger, choice }`、`Done { action }`；`code()`、`is_terminal()`；`Default` 为 `Idle`。
- `ResolveStep`：`Done(CloseAction)`、`SaveFailed`。
- `GuardError`：`TextHasControlChars`、`PromptAlreadyOpen`、`NotPrompting`、`AlreadyResolving`、`NotResolving`、`AlreadyResolved`、`NotResolved`；`code()`、`Display`、`std::error::Error`。

结构体：

- `KeyMap { pub escape: Choice }`：`DEFAULT` 的 `escape = Cancel`；`resolve(key, focused) -> Option<Choice>`。
- `Prompt`：`new(trigger, title, detail) -> Result<Prompt, GuardError>`；`trigger()`、`title()`、`detail()`、`choices() -> &[Choice]`、`initial_focus()`、`key_map()`、`escape_choice()`、`key_choice(key, focused)`、`is_destructive(choice)`、`focus_next(current)`、`focus_prev(current)`。
- `UnsavedChangesGuard`：`new()`、`state() -> GuardState`、`prompt() -> Option<&Prompt>`、`ask(trigger, title, detail) -> Result<Prompt, GuardError>`、`choose(choice) -> Result<(), GuardError>`、`resolve(save_succeeded: bool) -> Result<ResolveStep, GuardError>`、`reset() -> Result<(), GuardError>`。

`GuardError::code` 一览：

| 变体 | code |
|---|---|
| `TextHasControlChars` | `text_has_control_chars` |
| `PromptAlreadyOpen` | `prompt_already_open` |
| `NotPrompting` | `not_prompting` |
| `AlreadyResolving` | `already_resolving` |
| `NotResolving` | `not_resolving` |
| `AlreadyResolved` | `already_resolved` |
| `NotResolved` | `not_resolved` |

## 架构说明

### 判断与状态机

`decide` 的规则：

1. `crash_recovery == true`：返回 `RecoveryNoPrompt`（恢复路径不再弹框，无论是否有未保存更改）。
2. 否则 `has_unsaved == false`：返回 `Proceed`（干净文档永不保护）。
3. 否则返回 `Prompt { trigger }`（未保存更改，按触发来源弹框）。

`UnsavedChangesGuard` 的状态机：

```text
Idle --ask--> Prompting --choose--> Resolving --resolve--> Done
                  ^                      |                    |
                  |                      | save failed        | reset
                  +----------------------+                    v
                                                             Idle
```

- `ask`：`Idle -> Prompting`；对同一 trigger 重复 `ask` 返回同一个 `Prompt`（幂等）；对另一个 trigger 返回 `PromptAlreadyOpen`；处于 `Resolving` 返回 `AlreadyResolving`，`Done` 返回 `AlreadyResolved`。
- `choose`：`Prompting -> Resolving`；其余状态分别返回 `NotPrompting` / `AlreadyResolving` / `AlreadyResolved`。
- `resolve(save_succeeded)`：
  - `Resolving{Save}` 且保存成功：`Done{ProceedAfterSave}`。
  - `Resolving{Save}` 且保存失败：回到 `Prompting{同一 trigger}`，返回 `ResolveStep::SaveFailed`，提示框保持打开（可重试或取消）。
  - `Resolving{Discard}`：`Done{ProceedWithoutSaving}`。
  - `Resolving{Cancel}`：`Done{Abort}`。
  - 其余状态：`NotResolving` / `AlreadyResolved`。
- `reset`：`Done -> Idle`；其余状态返回 `NotResolved`。

所有被拒绝的转移都不改变 `state` 与 `prompt`（先校验，后改状态；保存失败不清理 prompt）。

### 幂等与单框

`UnsavedChangesGuard` 用 `Option<Prompt>` 只保存一个提示框。首次 `ask` 构建并保存；同一 trigger 再次 `ask` 直接返回保存的那一个（即使调用方传入不同文本也不重建）；不同 trigger 被拒绝。因此同一时刻最多一个提示框。

### 键盘与焦点

- `KeyMap::DEFAULT.escape = Choice::Cancel`：Esc 恒为 Cancel，与焦点无关。
- Enter 激活当前焦点（`key_choice(PromptKey::Enter, focused) == Some(focused)`）。
- 初始焦点 `INITIAL_FOCUS = Cancel`（安全项）。
- 焦点顺序 `FOCUS_ORDER = [Cancel, Save, Discard]`：从初始焦点向前一步是 `Save`（非破坏性），破坏性的 `Discard` 仅在刻意继续移动时到达。`focus_next` / `focus_prev` 以此顺序循环；对顺序外的当前项，向前从第一项、向后从最后一项开始。

### 保存失败

保存由宿主执行；本模块只接收 `save_succeeded`。`false` 时 `resolve` 回到 `Prompting` 并返回 `ResolveStep::SaveFailed`，`prompt()` 仍为 `Some`，宿主据此保持对话框打开。

## 数据说明

- 文本边界：标题截断到 `MAX_TITLE_CHARS`，详情截断到 `MAX_DETAIL_CHARS`，均按字符（`chars()`）在字符边界截断，不会切断多字节字符。
- 控制字符：标题或详情含任一控制字符（`char::is_control`）时，`Prompt::new` 与受其影响的 `ask` 返回 `GuardError::TextHasControlChars`，且在任何状态改变之前返回。
- 不回显：所有错误 `Display` 为固定英文固定句，不含调用方传入的标题或详情。
- 稳定 id 表：

| 类型 | id 值 |
|---|---|
| `Trigger::CloseDocument` | `close_document` |
| `Trigger::CloseWindow` | `close_window` |
| `Trigger::QuitApplication` | `quit_application` |
| `Trigger::OpenDocument` | `open_document` |
| `Trigger::NewDocument` | `new_document` |
| `Choice::Save` | `save` |
| `Choice::Discard` | `discard` |
| `Choice::Cancel` | `cancel` |
| `CloseAction::ProceedAfterSave` | `proceed_after_save` |
| `CloseAction::ProceedWithoutSaving` | `proceed_without_saving` |
| `CloseAction::Abort` | `abort` |
| `GuardState::Idle` / `Prompting` / `Resolving` / `Done` | `idle` / `prompting` / `resolving` / `done` |
| `GuardDecision::Proceed` / `Prompt` / `RecoveryNoPrompt` | `proceed` / `prompt` / `recovery_no_prompt` |

- i18n 标签键（占位，语言包后续补充）：`Choice::Save` 为 `dialog.save_changes_save`，`Choice::Discard` 为 `dialog.save_changes_discard`，`Choice::Cancel` 为 `dialog.save_changes_cancel`。本模块只给出键名，不含任何语言包内容。
- 无秘密：测试仅用明显的假值；模块不读取或保存任何敏感数据。

## 测试

模块内联 18 项确定性单元测试（`#[cfg(test)] mod tests`），覆盖：

| 范围 | 测试函数 |
|---|---|
| 干净文档永不保护（遍历所有 trigger） | `clean_document_is_never_guarded` |
| 未保存文档对所有 trigger 都保护 | `unsaved_document_is_guarded_for_every_trigger` |
| 崩溃恢复不弹重复框并返回自身结果 | `crash_recovery_raises_no_duplicate_prompt` |
| 三个选项的 id、标签键与结果动作 | `every_choice_has_an_id_a_label_and_an_action` |
| 保存成功：保存后关闭 | `a_successful_save_proceeds_after_saving` |
| Discard：不保存关闭 | `discard_proceeds_without_saving` |
| Cancel：取消关闭 | `cancel_aborts_the_close` |
| 保存失败：中止关闭并保持框打开（可重试/取消） | `a_failed_save_aborts_and_keeps_the_prompt_open` |
| Esc 恒为 Cancel（含破坏项获焦时） | `escape_is_always_cancel` |
| 初始焦点为安全项 Cancel | `initial_focus_is_the_safe_option` |
| 焦点默认移动不落到破坏性项 | `focus_movement_never_defaults_to_the_destructive_option` |
| 同 trigger 重复 ask 返回同一个 Prompt | `asking_twice_returns_the_same_prompt` |
| 所有非法转移被拒绝且不改变状态 | `illegal_transitions_are_refused_and_change_nothing` |
| 所有 error code 唯一且为 snake_case | `every_error_code_is_unique_and_snake_case` |
| Display 固定且不回显输入 | `error_display_is_fixed_and_does_not_echo_input` |
| 文本有界与控制字符拒绝（含多字节边界） | `bounded_text_and_control_characters_are_handled` |
| 极端输入（空串、未知 id、无 prompt）不 panic | `extreme_input_is_handled_without_panic` |
| trigger 与 state 的 id 往返 | `trigger_and_state_ids_round_trip` |

说明：`trigger_and_state_ids_round_trip` 与上表其余项合计覆盖稳定 id、状态码与动作码。合入后可在有 Rust 工具链的环境定向运行：

```bash
cargo test -p tracedraw --lib unsaved_changes_guard::
```

本机无 Rust 工具链，按团队约束未运行 `cargo build` / `cargo test` / `cargo clippy`；编译与测试结果以合入后云端 CI 为准。已做静态自查：无 em dash；非测试代码无 unwrap/expect/panic/todo/unimplemented/unreachable；仅使用 `std`；无对来自模块外数据的下标访问（均为 `get`）。

## 未接入界面的说明

本模块目前只注册（`mod unsaved_changes_guard;`），未接入任何界面或关闭流程。文件首行 `#![allow(dead_code)]` 用于尚未被调用的情况，避免未使用告警。接入时的建议流程（由后续 PR 完成）：

1. 在关闭文档 / 关闭窗口 / 退出 / 打开或新建文档前，先调 `decide(has_unsaved, trigger, crash_recovery)`。
2. 结果为 `Proceed`：直接关闭。`RecoveryNoPrompt`：恢复路径继续，不再弹框。
3. 结果为 `Prompt`：用 `Prompt::new(trigger, title, detail)` 构建提示数据，宿主据 `choices()`、`initial_focus()`、`key_map()` 绘制对话框。标题与详情由宿主给出（例如含文档名），本模块负责截断与拒绝控制字符。
4. 用户作答：`guard.choose(choice)` 进入 `Resolving`；若为 Save，宿主执行保存并调 `guard.resolve(save_succeeded)`；否则调 `guard.resolve(true)`（Discard/Cancel 不需要保存结果）。
5. `resolve` 返回 `SaveFailed` 时保持对话框打开；返回 `Done(action)` 时按 `CloseAction` 执行（`ProceedAfterSave` / `ProceedWithoutSaving` 继续关闭，`Abort` 取消关闭），随后 `guard.reset()`。
6. Esc 走 `prompt.escape_choice()`（恒为 Cancel）；初始焦点用 `prompt.initial_focus()`（恒为 Cancel）。宿主无需自行推导这些规则。

## 已知限制

- 模块不执行保存，也不读写任何文件：保存是否成功由宿主通过 `resolve(save_succeeded)` 告知。
- 一次只允许一个提示：不同触发的并发请求会被拒绝，需要宿主串行化关闭流程。
- 提示的标题与详情由宿主提供，模块只做截断与控制字符拒绝，不做本地化，也不回显被拒绝的文本。
- `decide` 对所有触发一视同仁，不区分触发来源的强弱；是否拦截只取决于是否有未保存更改与是否处于崩溃恢复。
- 模块不记录历史：一次提示结束后由宿主调用 `reset` 回到空闲，再开始下一次关闭。

## 回退步骤

本分支只新增文件与一行注册，未接入界面，回退安全，不影响现有行为：

1. 删除 `apps/tracedraw/src/unsaved_changes_guard.rs`。
2. 删除 `apps/tracedraw/src/lib.rs` 中的 `mod unsaved_changes_guard;` 一行（保持其余行不变）。
3. 删除本文档 `docs/fangcun/e172-unsaved-changes-guard.md`。

因为没有任何调用点，删除后 `cargo build -p tracedraw` 与现有行为均不受影响。
