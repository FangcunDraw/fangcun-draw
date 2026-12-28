# E172 未保存更改保护

原始决策层来自 #594，本次在 #488 中接入文档关闭、关闭全部与退出流程。关闭前对最后一个窗口的脏文档提问。初始焦点为取消，Tab 和 Shift+Tab 循环，Esc 终止整个退出流程。恢复窗口保持原样。保存时先等待另存为、覆盖确认或后台写入结束，只有同一绘图已标为保存时才继续关闭。文件仍有更改时返回确认框，切换绘图则停止该次关闭。

入口位于 apps/tracedraw/src/app.rs、documents.rs、interaction.rs、ui/dialogs.rs 与 ui/modal_template.rs。按钮与提示同步 24 个语言包。打开或新建其他绘图不改变原有的多标签行为。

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

## 验证和回退

保留决策层测试，增加键盘焦点、退出取消、保存等待和失败、恢复窗口与切换绘图测试。保存成功分支在测试中模拟引擎的标记，不代表实机写入。合并前查看云端测试并用虚构文档在窄窗口核验三个按钮、快捷键和另存为。回退时还原本次合并，未更改文档格式。
