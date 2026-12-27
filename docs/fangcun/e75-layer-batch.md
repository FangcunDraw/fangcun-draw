# E75 图层面板底部浮动批量操作栏（Issue #292）

- 日期：2026-12-27
- 基线：`origin/main` `4f08fc3`
- 分支：`feat/e75-layer-batch`
- 实现：`apps/tracedraw/src/layer_batch.rs`（纯逻辑，不依赖界面、网络、时钟或文件系统）
- 规格来源：Issue #292「图层面板底部浮动批量操作栏」与任务书

## 范围与边界

本 PR 只新增一个自包含的纯逻辑模块，为对象（图层）面板底部的浮动批量操作栏
提供规则：选中数量、单个与多个选择时九个动作里哪些可用（锁定、解锁、显示、
隐藏、成组、删除），参数与边界校验，以及生成一个原子批量计划，把所有动作作为
一次编辑应用、一次 `App::undo()` 还原。

本次不改界面、不加 24 个语言包、不动共享入口（`ui/theme.rs`、`settings.rs`、
`ui/dockers.rs`）。模块不自行变更文档：它只读文档，真正的变更通过现有批量入口
`Engine::run_batch` 执行；所有命令在一个历史步骤里应用，任一命令失败时整体回滚，
文档、选择与撤销历史保持原样。模块不使用 `std::fs`、`std::env`、`std::process`、
`SystemTime::now`、`Instant`、网络或线程，wasm32 安全；Rust 版本 2021；代码与
注释为英文，无 em dash；非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、
`unimplemented!`，也不对用户或文件数据做裸索引。

有关联但本 PR 不修改的既有实现：`assistant::batch`（`Plan`、`PlanStep`、`execute`、
`BatchError`、`MAX_STEPS`、`MAX_TARGETS`、`PlanLedger` 计划号行为）、
`assistant::guard`（`check_ids`、`source_file_read_only`、`GuardPolicy`、
`layer_holding`）、`assistant::snapshot::SelectionSnapshot`。锁定、解锁、显示、
隐藏、成组、删除这些命令无法用 `assistant::batch` 的 `PlanStep` 表达，因此本模块
改用同一套底层批量机制 `Engine::run_batch`（对象面板的批量锁定、隐藏、成组、删除
正是用它），从而保持「一次编辑、一次撤销、失败回滚」的语义。

## 可用性表格

`BatchBar::available(action)` 只依据当前选择，从不把选择扩大到整页：

| 动作 | 可用条件 |
|------|----------|
| `Lock`（锁定） | 至少一个选中对象处于未锁定状态 |
| `Unlock`（解锁） | 至少一个选中对象处于已锁定状态 |
| `Show`（显示） | 至少一个选中对象处于隐藏状态 |
| `Hide`（隐藏） | 至少一个选中对象处于可见状态 |
| `Group`（成组） | 至少选中两个对象 |
| `Delete`（删除） | 至少选中一个对象 |

没有选中时没有任何动作可用，操作栏应隐藏（`is_empty()` 为真）。

单个对象（未锁定、可见）时可用：`Lock`、`Hide`、`Delete`。
多个对象（均未锁定、可见）时可用：`Lock`、`Hide`、`Group`、`Delete`。

`available_actions()` 按 `BatchAction::ALL` 的固定顺序返回可用动作列表。

## 一次性批量与单次撤销语义

- `BatchBar::plan(action, plan_id)` 为整个选择生成一个 `BatchPlan`，其中每个动作
  合成一条命令（`SetLocked` / `SetVisible` / `Group` / `DeleteShapes`），命令
  数量最多 1 条，远小于 `MAX_STEPS`（20）；目标数量受 `MAX_TARGETS`（200）约束。
- `BatchPlan` 绑定生成时的 `SelectionSnapshot`。`apply()` 先检查计划号是否已成功
  （`PlanLedger`，记住最近 64 个），再检查快照是否仍成立（文档、页、对象、修订
  任一变化都判为过期），再校验边界与守卫，全部通过后才调用 `Engine::run_batch`。
- `Engine::run_batch` 把全部命令作为一个历史步骤应用：成功后正好一次
  `App::undo()` 即可还原；任一命令失败则文档与撤销历史回到第一次命令之前，选择
  不变，即「整批零修改」。
- 计划号一次性：同一个计划号第二次应用返回 `AlreadyApplied`，不产生任何改动。

## 接口表

| 项 | 说明 |
|---|---|
| `MAX_STEPS` | 复用 `assistant::batch::MAX_STEPS`（20） |
| `MAX_TARGETS` | 复用 `assistant::batch::MAX_TARGETS`（200） |
| `BatchAction` | 六个动作：`Lock`、`Unlock`、`Show`、`Hide`、`Group`、`Delete`；`ALL`、`id()`（snake_case）、`parse(&str) -> Option<BatchAction>` |
| `BatchBar` | 从当前选择构建：`from_selection(&App)`、`count()`、`is_empty()`、`label()`、`ids()`、`available(action)`、`available_actions()`、`plan(action, plan_id)` |
| `BatchPlan` | 已验证的批量计划：`id()`、`action()`、`commands()`、`targets()`、`len()`、`is_empty()` |
| `apply(&mut App, &BatchPlan)` | 通过 `Engine::run_batch` 原子应用；返回改变的去重目标数 |
| `run(&mut App, BatchAction, plan_id)` | `from_selection` + `plan` + `apply` 的便捷组合 |
| `BatchBarError` | 本模块类型化错误，带稳定短码 `code()` 与英文 `Display`；实现 `std::error::Error` |

调用顺序（宿主）：

```rust
use crate::layer_batch::{BatchAction, BatchBar, apply};

let bar = BatchBar::from_selection(&app);
if !bar.is_empty() && bar.available(BatchAction::Lock) {
    let plan = bar.plan(BatchAction::Lock, next_plan_id)?;
    apply(&mut app, &plan)?; // 一次编辑，一次撤销
}
```

## 错误码

`BatchBarError::code()` 的稳定 snake_case 短码，均唯一：

| 错误 | 短码 | 英文显示 |
|---|---|---|
| `EmptySelection` | `empty_selection` | Nothing is selected. |
| `ActionUnavailable` | `action_unavailable` | The action is not available for this selection. |
| `DuplicateIds` | `duplicate_ids` | The selection lists the same object more than once. |
| `TooManyTargets` | `too_many_targets` | The selection has more objects than one batch allows. |
| `TooManySteps` | `too_many_steps` | The plan has more steps than one batch allows. |
| `AlreadyApplied` | `already_applied` | This plan was already applied. |
| `Stale` | `stale` | The drawing or the selection changed; build the plan again. |
| `ReadOnly` | `read_only` | The drawing's file is read-only. |
| `Blocked` | `blocked` | The selection cannot be edited. |
| `Failed` | `batch_failed` | The batch could not be applied. |

错误信息不携带被拒的选择文本、文件名或对象名。

## 测试

`layer_batch::tests` 共 16 项，全部使用 `App::headless()` 与真实 `Shape`/`Command`
接口，经由真实批量执行器验证一次编辑与一次撤销。

| 测试 | 覆盖点 |
|---|---|
| `empty_selection_hides_the_bar` | 空选择隐藏操作栏，无可用动作，空文档不 panic |
| `one_item_availability_table` | 单个未锁定可见对象的可用动作表（Lock、Hide、Delete） |
| `many_item_availability_table` | 两个未锁定可见对象的可用动作表（加 Group） |
| `lock_applies_in_one_edit_and_undo_restores` | 锁定一次编辑、一次撤销还原 |
| `unlock_applies_when_objects_are_locked` | 已锁定对象解锁可用并应用，撤销恢复锁定 |
| `hide_applies_in_one_edit_and_undo_restores` | 隐藏一次编辑、一次撤销还原 |
| `show_applies_when_objects_are_hidden` | 已隐藏对象显示可用并应用，撤销恢复隐藏 |
| `group_applies_in_one_edit_and_undo_restores` | 成组成一个组、一次撤销还原 |
| `delete_removes_and_one_undo_restores` | 删除全部目标、一次撤销还原 |
| `unavailable_action_is_refused` | 不可用动作被拒且零修改 |
| `group_needs_two_items` | 成组至少需要两个对象 |
| `duplicate_ids_are_refused` | 重复 id 被拒且零修改 |
| `plan_id_reuse_is_refused` | 计划号重复应用被拒 |
| `oversized_selection_is_refused` | 超过 `MAX_TARGETS` 的选择被拒 |
| `error_codes_and_display_are_stable` | 10 个错误短码唯一非空、Display 非空、实现 `Error` |
| `action_ids_round_trip` | 动作 id 与 parse 往返、未知名称返回 None、id 唯一 |

## 接入计划（后续 PR）

- 操作栏渲染：在对象面板底部浮动栏里按 `available_actions()` 逐项显示按钮，
  `label()` 作为前导计数文案，`is_empty()` 为真时不绘制。
- 与画布选择同步且不触发刷新回路：栏只读当前 `app.selection`，构建 `BatchBar`
  时不做任何变更，也不主动 `request_repaint`；仅在用户点击后调用一次
  `apply`，通过引擎的常规历史步骤驱动重绘。
- 24 个语言包键与窄面板截图：本 PR 不加任何语言键；后续 PR 为 6 个动作标签、
  计数文案、10 个错误文案补齐 24 种语言，并在窄面板宽度下截图核对。
- 计划号来源：由宿主递增分配，并在每次成功应用后记录，避免重复提交。

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustfmt`、`clippy`、`rustc`），因此未运行
编译与测试。已完成：对照真实源码逐项核对 `Command` 的 `SetLocked`、`SetVisible`、
`Group`、`DeleteShapes` 变体与字段名，`Engine::run_batch` 的一次撤销与回滚语义，
`assistant::batch` 的 `MAX_STEPS`、`MAX_TARGETS` 与 `PlanLedger` 计划号行为，
`assistant::guard` 的 `check_ids`、`source_file_read_only`、`GuardPolicy`，
`SelectionSnapshot` 的快照与过期判定，以及 `app.assistant_plans` 字段；逐段按编译器
视角检查了所有结构体字面量字段是否齐全、借用与迁移、测试断言，确认非测试代码没有
`unwrap`、`expect`、`panic!`、`todo!` 与对用户数据的裸索引，没有 `std::fs`、时钟或
网络调用，没有新增依赖，没有 em dash。未验证：真实编译、`cargo test`、`cargo
clippy --tests`、`rustfmt` 与 wasm32 构建，均以云端 CI（工具链 1.97.0）为准。

## 可回退方法

删除 `apps/tracedraw/src/layer_batch.rs`、`docs/fangcun/e75-layer-batch.md`，并移除
`apps/tracedraw/src/lib.rs` 中的 `mod layer_batch;` 一行即可。该模块自包含，没有其他
模块引用，也没有界面或语言包改动，回退不影响其他功能。
