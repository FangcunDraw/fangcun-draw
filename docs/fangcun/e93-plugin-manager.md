# E93 插件管理器面板卡片模型（Issue #310）

- 日期：2026-12-27
- 基线：`origin/main` `0c1bd0f`
- 分支：`feat/e93-plugin-manager`
- 实现：`apps/tracedraw/src/plugin_manager.rs`（纯逻辑，不依赖界面、网络、时钟、线程或文件系统）
- 规格来源：Issue #310「插件管理器面板」与任务书

## 范围与边界

插件管理器面板为每个已安装插件显示一张卡片：插件标识、显示名称与版本、是否启用、
所申请的权限，以及是否有可用更新。宿主负责把卡片画到界面上，本模块只保存卡片数据、
有界列表，以及面板需要的少量判断（启用与停用、卸载可用性、权限摘要、文字与状态过滤）。

模块为纯逻辑且自包含：不使用 `std::fs`、`std::env`、`std::process`、`std::thread`、`std::net`，
不读时钟（不使用 `Instant`、`SystemTime`），不联网，因此在浏览器（wasm32）构建下同样安全。
所有集合与文本都有界：最多 [`MAX_PLUGINS`] 行，名称最多 `MAX_NAME_CHARS` 个字符，
版本最多 `MAX_VERSION_CHARS` 个字符，每行最多 `MAX_PERMISSIONS` 条权限，查询最多
`MAX_QUERY_CHARS` 个字符，并且都在字符边界处截断。模块对调用方输入永不 panic。

插件标识用 `crate::assistant::plugin_manifest::valid_name` 校验，因此行的 `id` 与清单里的
小写标识一致。权限摘要仅由 `Permission::name` 的固定名称拼成，因此不含任何密钥，并且
行数不超过 `MAX_SUMMARY_CHARS` 个字符。

本次不做界面、不加语言包、不读写磁盘，也不改动 `panels` 或其他模块的行为。

## 行字段与边界

`PluginRow` 含六个公开字段：

| 字段 | 类型 | 约束 |
|---|---|---|
| `id` | `String` | 必须是合法插件标识（`valid_name`），并在管理器中唯一 |
| `name` | `String` | 非空，字符数不超过 `MAX_NAME_CHARS` |
| `version` | `String` | 非空，字符数不超过 `MAX_VERSION_CHARS` |
| `enabled` | `bool` | 是否启用 |
| `permissions` | `Vec<Permission>` | 输入至多 `MAX_PERMISSIONS` 条，存储时去重并按权限名排序 |
| `has_update` | `bool` | 是否有可用更新 |

常量：

| 常量 | 值 | 含义 |
|---|---|---|
| `MAX_PLUGINS` | `256` | 列表最多行数 |
| `MAX_NAME_CHARS` | `80` | 显示名称最长字符数 |
| `MAX_VERSION_CHARS` | `32` | 版本文本最长字符数 |
| `MAX_PERMISSIONS` | `5` | 每行权限条目上限（清单共五种权限） |
| `MAX_QUERY_CHARS` | `64` | 搜索查询最长字符数，超出按字符截断 |
| `MAX_SUMMARY_CHARS` | `120` | 权限摘要最长字符数 |
| `NO_PERMISSIONS` | `"no permissions"` | 无权限时显示的摘要 |

`add` 按下列顺序校验：标识合法、名称非空且不超限、版本非空且不超限、权限条目不超过
`MAX_PERMISSIONS`、标识不重复、列表未达到 `MAX_PLUGINS`。任何一步失败都返回对应
`ManagerError` 且不写入列表。通过后把权限去重并按名称排序再入库。

## 过滤与排序

`ManagerFilter` 四种：`All`、`Enabled`、`Disabled`、`UpdateAvailable`，`ALL` 按面板顺序固定为
`[All, Enabled, Disabled, UpdateAvailable]`。`search(query, filter)` 同时应用状态过滤与文字过滤。

文字过滤对每一行的 `name` 做匹配：查询先按 `MAX_QUERY_CHARS` 个字符截断，再做 ASCII 大小写
折叠后按子串匹配，因此中文片段同样按子串命中；空查询匹配所有名称。`id` 只允许 ASCII，
故中文不能作为标识（会被 `InvalidId` 拒绝），中文只出现在显示名称里。

`rows()` 与 `search()` 返回只读引用视图，均按同一确定顺序排列，并截断到 `MAX_PLUGINS`：
先启用的行，再按名称升序，最后按 `id` 升序。调用方无法通过返回视图改动管理器。

## 启用、停用与卸载规则

- `set_enabled(id, bool)` 把指定插件设为启用或停用，返回是否发生变化。未知 `id`
  或设置成当前状态都是空操作，返回 `false`。
- `can_uninstall(id)` 只有在插件存在且当前为停用状态时才返回 `true`。启用中的插件必须先
  停用才能卸载；未知 `id` 返回 `false`。
- `remove(id)` 删除该行并释放其 `id`，返回是否删除；删除未知 `id` 为空操作返回 `false`。

## 权限摘要

`permission_summary(id) -> Option<String>` 把该行权限名用 `", "` 连接，按存储时已排序的名称
顺序输出，并截断到 `MAX_SUMMARY_CHARS` 个字符。没有权限的行返回 `NO_PERMISSIONS`，
未知 `id` 返回 `None`。摘要只由固定权限名构成，天然不含任何密钥，因此不需要额外的脱敏步骤。

## 接口

| 项 | 说明 |
|---|---|
| `MAX_PLUGINS` / `MAX_NAME_CHARS` / `MAX_VERSION_CHARS` / `MAX_PERMISSIONS` / `MAX_QUERY_CHARS` / `MAX_SUMMARY_CHARS` / `NO_PERMISSIONS` | 上表所列边界与常量 |
| `PluginRow` | `id`、`name`、`version`、`enabled`、`permissions`、`has_update`；构造器 `new(...)` 不做校验 |
| `ManagerFilter` | `All`、`Enabled`、`Disabled`、`UpdateAvailable`；`ALL` |
| `ManagerCounts` | `total`、`enabled`、`disabled`、`update_available`；`Default` |
| `ManagerError` | 8 种拒绝原因；`code()`、英文 `Display`、`std::error::Error` |
| `PluginManager` | `new()`、`add(PluginRow)`、`remove(&str)`、`is_empty()`、`counts()`、`rows()`、`search(&str, ManagerFilter)`、`set_enabled(&str, bool)`、`can_uninstall(&str)`、`permission_summary(&str)`、`update_available(&str)`、`Default` |
| `summarize_permissions(&[Permission])` | 生成有界权限摘要 |

```rust
use crate::plugin_manager::{ManagerFilter, PluginManager, PluginRow};

let mut manager = PluginManager::new();
manager.add(PluginRow::new(
    "batch-export",
    "批量导出助手",
    "1.2.0",
    true,
    Vec::new(),
    false,
))?;

let counts = manager.counts();
let visible = manager.search("导出", ManagerFilter::All);
let summary = manager.permission_summary("batch-export");
let removable = manager.can_uninstall("batch-export");
```

## 错误码

`ManagerError::code()` 共 8 个唯一蛇形短码，`Display` 均为固定英文句子，不回显被拒绝的输入：

| 变体 | 短码 | 触发条件 |
|---|---|---|
| `InvalidId` | `invalid_id` | 标识不是合法插件名 |
| `EmptyName` | `empty_name` | 显示名称为空 |
| `NameTooLong` | `name_too_long` | 名称超过 `MAX_NAME_CHARS` 个字符 |
| `EmptyVersion` | `empty_version` | 版本文本为空 |
| `VersionTooLong` | `version_too_long` | 版本超过 `MAX_VERSION_CHARS` 个字符 |
| `TooManyPermissions` | `too_many_permissions` | 权限条目超过 `MAX_PERMISSIONS` 条 |
| `DuplicateId` | `duplicate_id` | 同标识插件已存在 |
| `Full` | `full` | 列表已达到 `MAX_PLUGINS` 行 |

## 测试

`plugin_manager::tests` 共 18 项，全部在内存中运行，不联网、不读时钟、不访问文件。

| 测试 | 覆盖点 |
|---|---|
| `add_validates_the_identifier` | 非法标识（含空格、空串）被拒且不入库，合法标识可加入 |
| `add_enforces_the_name_and_version_bounds` | 空名称、超长名称、空版本、超长版本被拒，边界值被接受 |
| `duplicate_ids_are_refused` | 重复标识被拒，原有行保留 |
| `too_many_permissions_are_refused_and_duplicates_are_collapsed` | 超过上限被拒，重复权限被折叠并排序 |
| `the_list_is_full_at_the_row_limit` | 达到 `MAX_PLUGINS` 后再加入返回 `Full` |
| `search_is_ascii_case_insensitive_and_matches_chinese` | ASCII 大小写不敏感、中文子串命中、中文标识被拒、空查询匹配全部 |
| `the_status_filters_select_the_right_rows` | 四种状态过滤选中正确行 |
| `the_order_is_enabled_then_name_then_id` | 启用优先、再按名称、再按 `id` |
| `counts_report_each_group` | 空管理器计数为零，加入后总数与启用、停用、更新计数正确 |
| `enable_and_disable_report_changes_and_skip_no_ops` | 切换返回变化，重复设置与未知 `id` 为空操作返回 `false` |
| `uninstall_needs_a_known_disabled_plugin` | 仅已知且停用的插件可卸载，停用后可卸载，删除后释放 `id` |
| `permission_summary_is_bounded_and_secret_free` | 摘要按名称排序、有界、无密钥标记，空权限与未知 `id` 处理 |
| `update_available_reflects_the_row_flag` | 更新标志正确，未知 `id` 返回 `false` |
| `an_empty_manager_reports_empty` | 空列表、零计数、空搜索、未知权限摘要与卸载均正确 |
| `query_bounds_and_control_characters_are_safe` | 超长查询按字符截断仍可匹配，控制字符与多字节查询不 panic |
| `extreme_inputs_never_panic` | 超长名称与超大权限切片被拒且不入库，不 panic |
| `error_codes_are_unique_snake_case_and_messages_are_english` | 8 个短码唯一蛇形，消息为英文且不含 em dash，`Error` 可用 |
| `filters_and_the_row_order_are_stable` | `ManagerFilter::ALL` 顺序固定，同名行按 `id` 排序 |

## 接入方式

`apps/tracedraw/src/lib.rs` 在 `mod placeholder;` 与 `mod plugins;` 之间新增一行：

```rust
mod plugin_manager;
```

本次未接入界面，宿主尚未调用本模块。建议接线方式：

- 宿主持有已安装插件清单时，为每个插件构造 `PluginRow` 并调用 `add`，忽略被拒绝的行并记录短码。
- 面板头部用 `counts()` 显示总数与各分组，空列表用 `is_empty()` 显示空状态。
- 搜索框与状态选择把查询和 `ManagerFilter` 交给 `search`，直接渲染返回的只读行视图。
- 启用开关调用 `set_enabled`；卸载按钮先看 `can_uninstall`，启用中的插件提示先停用，
  再调用 `remove`。
- 卡片权限区展示 `permission_summary` 的文本；更新徽标读取 `update_available`。

云端可运行以下命令验证（本环境无 Rust 工具链，未本地运行）：

```sh
cargo test -p tracedraw --lib plugin_manager
cargo clippy --workspace --tests
cargo build -p tracedraw
```

## 未验证项

本机没有 Rust 工具链，因此未运行真实编译、`cargo test`、`cargo clippy --tests`、`rustfmt`
或 wasm32 构建，以上以云端 CI 为准。已对照真实源码复核 `plugin_manifest::valid_name` 与
`Permission`（含 `name()`、`ALL`）的签名与可见性，逐段检查所有权、借用与类型，确认非测试
代码不含 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!` 或对数据的裸索引，不含
文件系统、时钟、线程或网络调用，没有新增依赖，没有 em dash，未改动其他模块。

## 可回退方法

删除 `apps/tracedraw/src/plugin_manager.rs` 与 `docs/fangcun/e93-plugin-manager.md`，并移除
`apps/tracedraw/src/lib.rs` 中的 `mod plugin_manager;` 一行即可。该模块自包含，没有其他模块
引用，也没有界面或语言包改动，回退不影响插件清单、工具契约、沙箱、审计或安装管理。

本模块的测试只覆盖自身的纯逻辑，不涉及既有界面的字体选择器测试。
