# E03 方寸助手预设管理器（GitHub Issue #173）

分支：`feat/e03-preset-manager`（基于 `origin/main` d219e2a）
范围：`apps/tracedraw/src/preset_manager.rs`（新增）、`apps/tracedraw/src/lib.rs`（新增 `mod preset_manager;` 一行）、`docs/fangcun/e03-preset-manager.md`（本文）。仅纯逻辑，不含界面与语言包，状态为草稿（Draft），不提交、不暂存、不推送。

## 目标

在既有的 `assistant::presets` 之上新增一个纯逻辑的预设管理器 `PresetManager`，对用户自定义预设提供保存、重命名、删除、复制、JSON 导入预览、导入合并、导出、计数与上限校验。所有字段校验、大小上限与合并规则都复用 `assistant::presets` 的真实函数，不重复实现；本模块不读文件系统、环境变量、进程、时钟、线程或网络。

## 设计约束

- edition 2021；代码与注释英文；全文不含破折号。
- 非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不做裸索引。
- 模块顶部使用 `#![allow(dead_code)]`：本模块是纯逻辑，在管理界面接入前没有调用方，允许临时未使用。

## 复用关系（不修改 presets.rs）

- `save_custom`：同名（去首尾空白比较）替换，列表满 64 条（`MAX_CUSTOM_PRESETS`）时仍可替换、不可新增。
- `rename_custom`：校验新名称（空、超长、控制字符、与他人重名均拒绝）。
- `remove_custom`：按名称删除并返回已存名称，缺失返回 `None`。
- `export_json`：导出前逐条校验，拒绝空列表、非法字段、重名与超过 64 KB 的结果。
- `parse_import`：解析前先判字节数上限，整份校验 JSON 形状、版本、条数、重名与各字段，坏数据整份拒绝。
- `merge_import`：同名替换、其余新增，合并后超过 64 条则整份失败且不改动已保存列表。

## 管理器操作表

| 方法 | 作用 | 复用的 presets API | 成功返回 |
| --- | --- | --- | --- |
| `new()` | 建立空管理器 | 无 | `PresetManager` |
| `presets()` | 读取已保存列表 | 无 | `&[Preset]` |
| `count()` | 已保存条数 | 无 | `usize` |
| `save(name, instruction, category)` | 保存当前指令为预设，同名替换 | `save_custom` | `SaveResult`（`Added` 或 `Replaced`） |
| `rename(old, new)` | 重命名，校验并拒绝重名 | `rename_custom` | `()` |
| `delete(name)` | 删除并返回已存名称 | `remove_custom` | `String` |
| `duplicate(name, new_name)` | 以新名复制一份，保留分类与指令 | `save_custom` | `()` |
| `import_preview(bytes)` | 只读预览，给出条数、名称、冲突名 | `parse_import` | `ImportPreview` |
| `merge(bytes, overwrite)` | 合并导入，可覆盖或仅新增 | `parse_import` 加 `merge_import` | `MergeOutcome` |
| `export()` | 导出为带版本的 JSON 文本 | `export_json` | `String` |
| `MAX_PRESETS` | 列表上限常量，直接复用 `MAX_CUSTOM_PRESETS` | 无 | `const usize = 64` |

## 重名与合并规则

- 保存重名：去首尾空白比较，命中已存名称则原地替换，返回 `SaveResult::Replaced`；未命中则新增，返回 `SaveResult::Added`。
- 重命名重名：目标名已被其他预设占用时拒绝，错误码 `duplicate_name`，列表保持不变。
- 复制：目标名已存在（包括等于源名）一律拒绝 `duplicate_name`，避免复制悄悄覆盖别的预设；复制保留源分类与指令。
- 导入预览：完全只读，返回 `count`（条数）、`names`（按文件顺序的名称）、`conflicts`（已在本机保存、合并时会被替换的名称）。
- 合并 `overwrite = true`：直接调用 `merge_import`，同名替换，`replaced` 计入替换数，`skipped` 为 0。
- 合并 `overwrite = false`：先剔除与本机同名的冲突项（计入 `skipped`），再把剩余新名称交给 `merge_import` 只做新增，`replaced` 为 0。
- 两种合并都在改动前整份校验；合并后超过 64 条返回 `too_many`，已保存列表保持不变。

## 错误码

`PresetManagerError` 有两种来源：`Preset(PresetError)` 承接 presets 模块的类型化错误，`NotFound` 表示管理器自身的目标缺失。`code()` 返回稳定的 snake_case 代码，`Display` 为固定英文，不回显任何字段值。

| 情形 | `code()` | `Display` |
| --- | --- | --- |
| 目标预设缺失 | `not_found` | preset not found |
| 名称为空 | `name_empty` | preset name is empty |
| 名称过长 | `name_too_long` | preset name is too long |
| 名称含控制字符 | `name_invalid` | preset name has control characters |
| 分类过长 | `category_too_long` | preset category is too long |
| 分类含控制字符 | `category_invalid` | preset category has control characters |
| 指令为空 | `instruction_empty` | preset instruction is empty |
| 指令过长 | `instruction_too_long` | preset instruction is too long |
| 指令含控制字符 | `instruction_invalid` | preset instruction has control characters |
| 超过列表上限 | `too_many` | too many presets |
| 空列表（导出/导入） | `no_presets` | there are no presets |
| 文件过大 | `too_large` | preset file is too large |
| JSON 非法 | `bad_json` | preset file is not valid JSON |
| 版本不支持 | `unsupported_version` | preset file version is not supported |
| 重名 | `duplicate_name` | a preset with that name already exists |

## 公开 API

- 常量：`MAX_PRESETS: usize`。
- 类型：`PresetManager`、`PresetManagerError`、`SaveResult`、`MergeOutcome`、`ImportPreview`。
- 方法：`PresetManager::new/presets/count/save/rename/delete/duplicate/import_preview/merge/export`。
- `PresetManagerError::code()` 与 `Display`、`std::error::Error` 实现。

## 测试

模块内 `tests` 共 20 个离线单元测试，全部覆盖纯逻辑，不依赖文件系统：

- `a_new_manager_is_empty`
- `saving_adds_then_lists_the_preset`
- `saving_the_same_name_replaces_in_place`（重名策略）
- `renaming_changes_the_name_and_keeps_the_rest`
- `renaming_onto_a_taken_name_is_refused`
- `renaming_to_an_invalid_name_is_refused`
- `renaming_a_missing_preset_is_not_found`
- `deleting_removes_the_preset_and_a_missing_one_is_not_found`
- `duplicating_copies_the_source_under_a_new_name`
- `duplicating_onto_a_taken_name_is_refused`
- `duplicating_a_missing_source_is_not_found`
- `import_preview_reports_count_names_and_conflicts`
- `import_preview_rejects_invalid_and_oversized_files`
- `merge_without_overwrite_keeps_existing_and_adds_new`
- `merge_with_overwrite_replaces_conflicts`
- `export_round_trips_through_parse_import`
- `export_of_an_empty_manager_is_refused`
- `the_list_limit_is_enforced_and_replacing_at_the_limit_still_works`（边界）
- `error_codes_are_stable`
- `display_is_fixed_english_and_the_error_trait_is_implemented`
- `extreme_inputs_are_refused_without_panicking`（超长名称、超长指令、超大文件、坏 JSON、空文件均返回错误不 panic）

## 集成计划（后续）

- 管理界面（保存、重命名、删除、复制、导入预览、合并覆盖开关、导出）后续接入 `ui/assistant_docker.rs` 的预设区，复用本模块方法。
- 24 个语言包的 `preset.*` 键与配套界面文案、截图后续补充；本模块当前不含界面与语言包，因此不新增任何语言键。
- 界面层的文件读写将走 `crate::files`，不在桌面端直接调用 `std::fs` 或 `rfd`。

## CI 说明

本机未安装 Rust 工具链，按要求未运行 `cargo`。请在云端 CI 验证：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`（固定工具链 1.97.0）、`merged-work` 检查与 wasm 网页版构建。

## 回退

回退本改动即可恢复原状：删除 `apps/tracedraw/src/preset_manager.rs`、`apps/tracedraw/src/lib.rs` 中的 `mod preset_manager;` 一行、以及本文。不触碰既有 `assistant/presets.rs` 与设置，无数据迁移。
