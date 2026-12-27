# E70 连接管理器提供商卡片（Issue #287）

连接管理器按提供商逐条展示连接：每条是一张「提供商卡片」，含提供商摘要、状态徽标、能力计数，以及编辑、测试、删除、设为默认四个动作的可用性与原因。本模块只提供这张卡片以及整个卡片列表的纯逻辑视图模型。

## 基线与分支

- 基线提交：`origin/main` 的 `d219e2a`（Merge pull request #405）。
- 工作分支：`feat/e70-provider-card`。
- 新增文件仅三个：`apps/tracedraw/src/provider_card.rs`、`lib.rs` 中的一行 `mod provider_card;`、本中文文档。

## 范围与边界

- 复用真实类型：`crate::assistant::provider` 的 `ProviderConfig`（含 `validate()`）、`BaseUrl`、`Secret`（脱敏），以及 `crate::assistant::capability_check` 的 `Capability`、`Outcome`、`CapabilityChecks`。不复制枚举、不重复错误文本、不改动这两个模块。
- 视图模型只读、无副作用：不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、网络或线程；非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不对用户或文件数据做裸索引。使用 `#![allow(dead_code)]`，因为当前仅纯逻辑装配、界面尚未接入。
- 本次是 Draft：不含界面实现，不改 `ui/connections.rs`，不加语言包键，不出截图；界面接入与 24 个语言键留到后续 PR。
- 文档、注释、错误文本均为英文，中文只在本说明。全仓库禁用破折号，本文与代码都用普通连线符号。

## 卡片内容

`ProviderCard` 含四部分：

- `id`：有界标识，空白 id 被拒绝（`CardError::EmptyId`），超长按字符边界截到 `MAX_ID_CHARS`。
- `summary`：`ProviderSummary`，仅含 `name`、`model`、`host`（基础地址的主机名，含端口）、`key_ref` 四个字段，各自 trim 后截到 `MAX_TEXT_CHARS`。
- `status`：`CardStatus` 状态徽标。
- `capabilities`：`CapabilityCounts` 能力计数。

## 状态表（CardStatus）

`CardStatus::derive(counts, config_valid)` 按下列顺序判定，先命中先用：

1. 配置无效（`config.validate()` 失败）：`NotConfigured`。
2. 无能力被声明（四项结果全为 `Unsupported`）：`NotConfigured`。
3. 有失败且无通过：`Offline`。
4. 有失败且有通过：`Warning`。
5. 无失败但仍有已声明能力未检测：`Warning`。
6. 其余（所有已声明能力均通过）：`Ready`。

| 状态 | `code()` | 含义 |
|---|---|---|
| `Ready` | `ready` | 设置有效，所有已声明能力检测通过 |
| `Warning` | `warning` | 部分可用：有通过也有失败，或仍有未检测的已声明能力 |
| `Offline` | `offline` | 设置有效且有能力声明，但全部检测失败、无一通过 |
| `NotConfigured` | `not_configured` | 尚未配置：设置无效，或没有任何能力被声明 |

能力计数 `CapabilityCounts` 对 `Capability::ALL`（4 项）逐项统计 `Passed`、`Failed`、`Unchecked`、`Unsupported` 的条数，并提供 `declared()`（总数减 `Unsupported`）与 `total()`（恒为 4）。

## 动作表（CardAction）与可用性

`ProviderCard::actions(ActionContext)` 固定返回 `Edit`、`Test`、`Remove`、`SetDefault` 四个 `ActionAvailability`，顺序不可变。每个 `ActionAvailability` 含 `action()`、`enabled()`、`reason()`、`reason_code()`。`ActionContext` 由调用方给出 `busy`、`read_only`、`is_last` 三个状态。

判定规则（同一动作内自上而下，先命中先用）：

| 动作 | `code()` | 可用条件 | 不可用原因 |
|---|---|---|---|
| `Edit` | `edit` | 非只读 | `ReadOnly` |
| `Test` | `test` | 非只读、非忙碌、有密钥引用 | 依次 `ReadOnly`、`Busy`、`MissingKey` |
| `Remove` | `remove` | 非只读、非最后一个 | 依次 `ReadOnly`、`LastProvider` |
| `SetDefault` | `set_default` | 非只读、有密钥引用 | 依次 `ReadOnly`、`MissingKey` |

`ActionReason` 取值与短码：

| 原因 | `code()` | 含义 |
|---|---|---|
| `MissingKey` | `missing_key` | 无密钥引用，无法测试或设为默认 |
| `Busy` | `busy` | 已有检测或测试在进行 |
| `ReadOnly` | `read_only` | 连接管理器当前只读 |
| `LastProvider` | `last_provider` | 仅剩此提供商，不允许删除 |

说明：`MissingKey` 只依据密钥引用（`key_ref`）是否为空判定，不涉及密钥本体；「最后一个提供商不能删除」由 `ProviderCardSet::action_context` 依列表长度置 `is_last`。

## 摘要与脱敏规则

- `ProviderSummary` 只保存 `name`、`model`、`host`、`key_ref`。`host` 由 `BaseUrl::parse` 解析后取 `origin()` 去掉 `scheme://` 前缀得到（含端口；无法解析时为空串）。
- 卡片自始至终不持有 `Secret` 本体，只持有 `key_ref`。因此 `summary_line()`、`Debug` 输出与 `key_ref()` 都不可能显示密钥。
- `summary_line()` 用 ` | ` 连接非空字段并以 `key <key_ref>`（引用为空时写 `no key`）结尾，整行截到 `MAX_SUMMARY_CHARS`，纯英文、无密钥。
- `key_ref()` 仅返回密钥引用。
- `contains_secret(&Secret)` 扫描已保存文本是否含密钥值，正常情况下恒为 false，供测试证明脱敏保证。

## 卡片集合（ProviderCardSet）

连接管理器展示的整张列表由 `ProviderCardSet` 表示：

- `build(entries)`：`entries` 为 `(id, &ProviderConfig, &CapabilityChecks)` 三元组切片；空白 id 抛 `EmptyId`，重复 id 抛 `DuplicateId`；首张卡片成为默认。
- `cards()`、`len()`、`is_empty()`、`default_id()`。
- `action_context(id, busy, read_only)`：已知 id 返回 `ActionContext`（`is_last` 取 `len() <= 1`），未知 id 返回 `None`。
- `set_default(id)`：已知 id 设为默认，未知 id 抛 `UnknownId`。

## 有界常量

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_ID_CHARS` | `64` | 卡片 id 字符上限 |
| `MAX_TEXT_CHARS` | `120` | 摘要单字段（名称、模型、主机、密钥引用）字符上限 |
| `MAX_SUMMARY_CHARS` | `320` | 一行摘要字符上限 |

所有截断按字符边界进行，ASCII 与中文都不会被切成半个字符，也从不回显无界输入。

## 接口

| 项 | 说明 |
|---|---|
| `CardStatus` | `Ready`、`Warning`、`Offline`、`NotConfigured`；`derive(counts, config_valid)`、`code()` |
| `CardAction` | `Edit`、`Test`、`Remove`、`SetDefault`；`ALL`、`code()` |
| `ActionReason` | `MissingKey`、`Busy`、`ReadOnly`、`LastProvider`；`code()` |
| `ActionAvailability` | `action()`、`enabled()`、`reason()`、`reason_code()` |
| `ActionContext` | `busy`、`read_only`、`is_last`（均 `pub`，实现 `Default`） |
| `ProviderSummary` | `name()`、`model()`、`host()`、`key_ref()` |
| `CapabilityCounts` | `from_checks(&CapabilityChecks)`、`passed()`、`failed()`、`unchecked()`、`unsupported()`、`declared()`、`total()` |
| `ProviderCard` | `build(id, config, checks)`、`id()`、`summary()`、`status()`、`status_code()`、`capabilities()`、`key_ref()`、`summary_line()`、`contains_secret(&Secret)`、`actions(ActionContext)` |
| `ProviderCardSet` | `build(entries)`、`cards()`、`len()`、`is_empty()`、`default_id()`、`action_context(id, busy, read_only)`、`set_default(id)` |
| `CardError` | `EmptyId`、`DuplicateId`、`UnknownId`；`code()`、英文 `Display`、`std::error::Error` |

## 错误码

`CardError` 的稳定短码与英文说明（固定文本，不回显任何输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `EmptyId` | `empty_id` | `the provider card id is empty` |
| `DuplicateId` | `duplicate_id` | `a provider card with this id already exists` |
| `UnknownId` | `unknown_id` | `no provider card has this id` |

## 测试

`provider_card::tests` 共 23 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `card_builds_from_valid_config` | 有效配置构建卡片：id、摘要名称/模型/主机、密钥引用、`Ready` 状态 |
| `empty_id_is_refused` | 空白 id 返回 `EmptyId` |
| `id_and_summary_are_bounded` | 超长 id 与名称按字符边界截断到上限 |
| `status_not_configured_when_nothing_declared` | 全 `Unsupported` 得 `NotConfigured` |
| `status_not_configured_when_config_invalid` | 配置无效（非 HTTPS）得 `NotConfigured` |
| `status_offline_when_all_fail` | 全部失败、无一通过得 `Offline` |
| `status_warning_when_partly_fail` | 有通过有失败得 `Warning` |
| `status_warning_when_unchecked_remain` | 有通过但仍有未检测得 `Warning` |
| `capability_counts_reflect_outcomes` | 计数与 `declared`、`total` 正确 |
| `actions_are_ordered_and_enabled_by_default` | 四动作顺序固定，默认全部可用 |
| `busy_disables_test` | 忙碌仅禁用 `Test`，原因 `Busy`；`Edit` 不受影响 |
| `last_provider_cannot_be_removed` | 单卡片 `Remove` 禁用（`LastProvider`）；两卡片首个可删 |
| `read_only_disables_all_actions` | 只读禁用全部动作，原因 `ReadOnly` |
| `missing_key_disables_test_and_set_default` | 无密钥引用禁用 `Test`/`SetDefault`（`MissingKey`），`Edit`/`Remove` 不受影响 |
| `summary_line_is_bounded_and_has_no_secret` | 摘要含名称、模型、主机、引用，受上限约束，无密钥 |
| `key_ref_returns_reference_only` | `key_ref()` 只返回引用，不等于密钥 |
| `card_never_contains_secret` | `contains_secret` 恒 false；`Debug` 与摘要无密钥；空密钥也不误报 |
| `set_refuses_duplicate_id` | 重复 id 返回 `DuplicateId`；空白 id 返回 `EmptyId` |
| `set_default_flow` | 默认为首张；`set_default` 切换；未知 id 返回 `UnknownId`；未知 id 无上下文 |
| `error_codes_are_unique_and_non_empty` | 三个错误短码唯一且非空 |
| `error_display_and_trait_object` | `Display` 文本正确，可作为 `std::error::Error` |
| `status_action_and_reason_codes_are_stable` | 状态、动作、原因短码稳定 |
| `no_panic_on_extremes` | 空集合、空配置、非法地址不 panic；仍为 `NotConfigured`、主机为空、摘要受界、无密钥 |

## 集成计划（后续 PR）

- 界面：在连接管理器的提供商列表里逐条渲染 `ProviderCard`：摘要行用 `summary_line()`，徽标用 `status_code()` 映射颜色，动作按钮用 `actions()` 的可用性禁用；删除按钮在 `is_last` 时禁用，忙碌时禁用测试。
- 列表装配：用 `ProviderCardSet::build` 从配置与最近能力检测结果构建，`set_default` 落默认提供商。
- 语言包：新增 24 个语言键，覆盖四个状态名、四个动作名、四个原因名、摘要占位等；键名遵循 `conn.provider_*` 命名，具体键表在界面 PR 中给出。
- 截图：界面 PR 需附未配置、警告、离线、就绪四种状态，以及只读、忙碌、最后一张卡片等禁用态的截图。
- 本次 Draft 不改 `ui/connections.rs`，不引入语言键，保持纯逻辑可独立合并。

## CI 说明

本机无 Rust 工具链，无法本地 `cargo build`、`cargo test`、`cargo clippy` 或截图，均由云端 CI 验证：

- `cargo test -p tracedraw --lib provider_card::tests` 验证本模块 23 项测试。
- `cargo clippy --workspace` 在固定工具链 1.97.0 上以 `-D warnings` 检查库 crate，应无告警；模块使用 `#![allow(dead_code)]` 以免纯逻辑装配阶段产生未使用告警。
- 若 `app-test` 聚合任务失败而分片多为 `cancelled`，通常是新一轮运行取代旧结果的假失败，先确认当前提交的 `app-test` 是否已重新排队，仅对真实失败分片取日志修复。

## 可回退方法

回退本 PR 的合并提交即可：删除 `provider_card.rs`、移除 `lib.rs` 的一行 `mod provider_card;`、删除本文档。没有新增持久化设置、密钥存储或语言键，无需迁移用户数据。
