# E75 图层面板底部浮动批量操作栏（Issue #292）

- 日期：2026-12-27
- 基线：`origin/main` `4f08fc3`
- 分支：`feat/e75-layer-batch`
- 实现：`apps/tracedraw/src/layer_batch.rs`（纯逻辑，不依赖界面、网络、时钟或文件系统）
- 规格来源：Issue #292「图层面板底部浮动批量操作栏」与任务书

## 范围与边界

复用对象面板既有的批量操作入口，将其固定在可滚动的树和底部工具栏之间。只在有明确选择时显示。面板宽度不足时按钮换行，计数区分对象、图层与仅供解锁的标记。执行后状态栏显示变更数量或失败原因。图层和对象混合选择、只读、层级越界、锁定等限制沿用原有检查。

对象操作的可用性来自 `BatchBar::available_for`，按文档、版本、页面和选择缓存动作，不缓存对象文本。批量删除只作用于明确选择，拒绝需要扩大选区、遗漏部分图层或删除页面最后一个图层的请求。对象删除使用检查过的 `BatchPlan`，将文本重排命令和删除一起提交。已有的层级调整、分组、取消分组和锁定标记仍走原来的命令路径。操作条不直接修改文档，无新增偏好或网络请求。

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

## 界面与验证

`cargo test -p tracedraw --lib ui_pr336_shots` 模拟 180 点窄面板的点击，检查删除两项仅增加一次撤销、清空后隐藏与撤销还原。设置 `FANGCUN_SHOTS` 可输出两档截图。另运行 `cargo test -p tracedraw --lib layer_batch` 和 `cargo test -p tracedraw --lib objects_docker` 覆盖批量规则、不可编辑状态与原有图层交互。

回退时撤销对应合并提交，保留既有对象面板功能。
