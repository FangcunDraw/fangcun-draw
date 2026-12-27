# E70 连接管理器提供商卡片（Issue #287）

`provider_card.rs` 为连接列表定义提供商摘要、状态、能力计数和操作规则。
共享 AI 服务设置复用该模型构建预设卡片。连接管理器保留独立的检测通道。

## 基线与分支

- 基线提交：`origin/main` 的 `d219e2a`（Merge pull request #405）。
- 工作分支：`feat/e70-provider-card`。

## 范围与边界

- 复用真实类型：`crate::assistant::provider` 的 `ProviderConfig`（含 `validate()`）、`BaseUrl`、`Secret`（脱敏），以及 `crate::assistant::capability_check` 的 `Capability`、`Outcome`、`CapabilityChecks`。不复制枚举、不重复错误文本、不改动这两个模块。
- 视图模型只读、无副作用：不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、网络或线程；非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不对用户或文件数据做裸索引。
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

## 面板接入

- 在连接管理器点「共享 AI 服务」打开 AI 服务设置。`ui/provider_cards.rs` 以一至四列显示九个内置预设和自定义入口。
  选中卡片有高亮。文字、生图、改图徽标表示预设支持的操作，实际可用性需要手动测试连接。
- 选择不同的预设会切换共享服务和模型。自定义入口只聚焦地址栏。切换提供商或更改实际地址时，
  清除共享服务的会话密钥、记住的密钥和旧模型列表。卡片及提示不显示用户地址或密钥。
- 绘图或生图服务忙碌时禁止切换。选择卡片不会发请求，也不会修改连接管理器的两个独立检测通道。
  上文的状态、删除和设为默认等规则属于列表模型。预设卡片仅供选择，检测仍由用户手动发起。
- 24 个语言包各新增五个 `aipreset.*` 键，用于共享服务入口、三种能力和编辑地址。

## 验证与回退

模型测试可按 `provider_card::tests` 过滤。界面测试包括
`switching_targets_only_the_shared_service_and_forgets_old_secrets`、
`cancel_restores_the_session_key_only_in_memory_with_the_original_endpoint` 和 `ui_pr410_shots`。
回退时一并撤销共享服务入口、预设卡片、设置页调用、模型注册和对应语言键，保留独立连接数据。
