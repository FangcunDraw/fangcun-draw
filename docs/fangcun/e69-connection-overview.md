# E69 连接管理器总览面板（Issue #286，PR #354）

在方寸助手中展开连接管理即可查看两条通道的配置状态、可用数量、上次检测结果和时间。点击「一键检测」才会发起连接检查。

## 范围与边界

本模块为连接管理器顶部的总览面板提供纯数据模型，输入是
`crate::assistant::capability_check` 的逐能力检查结果，输出是总览需要的小型模型：
在线与离线的摘要计数、两张频道状态卡、最近一次检查时间、一键检查按钮与忙碌状态、
三种整体状态（未配置、部分可用、全部可用，另加离线），以及一条带修复入口的离线原因。

- 复用真实能力类型：直接使用 `Capability`、`Outcome`、`CapabilityChecks`、`Failure`
  （及其 `key()`）、`Unsupported`，不复制枚举、不重复错误文本。
- 纯逻辑：不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、
  网络或线程；非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，
  也不对用户或文件数据做裸索引。
- `ui/connections.rs` 和 `ui/connection_status.rs` 负责顶部条形指标、通道卡片、检测按钮和修复跳转，沿用示例服务目录和四项能力的最近结果。
- `assistant/capability_panel.rs` 负责串行执行、取消排队和记录完成时间。已有单项检测和总览共用同一个工作线程槽位。
- 总览只显示本地化状态和预设失败原因，不输出地址、模型、密钥引用、会话密钥或服务原始返回。界面文案使用 `conn.overview_*` 等语言键。

## 状态表

界面先检查 AI 开关、配置有效性和能力声明，再按下表汇总。已配置但还没检测时显示「未检测」，AI 关闭时显示关闭原因。条形指标按最近成功的通道计数，底部连接设置标题的徽标按配置有效的通道计数。检测中保留最近结果，并在正在检测的卡片和按钮上显示忙碌状态。


`OverviewState` 有四个状态，各带稳定 snake_case `code()`。整体状态由两张频道卡的在线数量推导：

| 状态 | `code()` | 含义 | 推导 |
|---|---|---|---|
| `NotConfigured` | `not_configured` | 尚未配置：没有任何频道在线，也没有频道被检查并失败 | 在线数为 0 且无失败频道 |
| `PartiallyAvailable` | `partially_available` | 至少一个频道在线，但不是全部 | 在线数大于 0 且小于频道数 |
| `AllAvailable` | `all_available` | 全部频道在线 | 在线数等于频道数 |
| `Offline` | `offline` | 已配置但全部离线：在线数为 0 且至少一个频道被检查后失败 | 在线数为 0 且有失败频道 |

频道卡自身另有 `ChannelStatus`，取值 `Online`(online)、`Offline`(offline)、
`Pending`(pending)、`NotConfigured`(not_configured)，由该频道覆盖的能力结果推导：

- 任一能力 `Passed`：`Online`。
- 没有 `Passed` 但有 `Failed`：`Offline`。
- 没有 `Passed`、没有 `Failed`，但有 `Unchecked`：`Pending`。
- 全部 `Unsupported`：`NotConfigured`。

## 频道映射表

`ChannelId` 有两个频道，各带稳定 `code()` 与复用连接管理器既有名称键的 `name_key()`。
每个频道卡覆盖哪几项能力由 `ChannelId::capabilities()` 给出并在此说明：

| 频道 | `code()` | `name_key()` | 覆盖能力 | 理由 |
|---|---|---|---|---|
| 文本规划 | `text` | `conn.text` | `Capability::Text`、`Capability::Vision` | 文本规划连接同时服务文字与看图，两项能力属于同一连接 |
| 图像生成 | `image` | `conn.image` | `Capability::Image`、`Capability::Upscale` | 图像生成连接同时服务生图与放大，两项能力属于同一连接 |

这一分组与检查面板在「编辑一个服务不得影响另一个」时采用的分组一致：文本与视觉在一侧，
图像与放大在另一侧。每张 `ChannelCard` 含 `id()`、`status()`、`detail()`、`online()`；
`detail()` 是有界的一行短文本（如 `1 of 2 capabilities ready` 或失败的 `Failure::key()`）。

## 摘要计数

`Overview` 的摘要计数以频道为单位，`MAX_CHANNELS = 2`：

- `available_count()`：在线频道数。
- `total_count()`：总览展示的频道数，恒为 `MAX_CHANNELS`。
- `online()`：是否至少一个频道在线（助手尚能做点事），即在线数大于 0。
- `channel_cards()`：按 `ChannelId::ALL` 顺序返回两张卡。

## 忙碌与一键检查规则

点击「一键检测」后，界面把已配置且已声明能力的通道按文本、图像顺序排入队列。每条连接最多检查一次，忙碌时不能再次启动。复用已有连接探测，不生成图片，不自动重试。服务商可能对检测请求收费。图像通道的探测只确认服务响应，不能保证实际生图可用。

队列只保存能力标识。每次启动前重新读取会话密钥或配置中的密钥引用。编辑配置或会话密钥会清除后续队列，并使对应通道的旧结果失效。关闭助手或折叠外层连接分区后取消排队。关闭 AI 还会忽略在途回复，已经发出的请求无法撤回。

工作线程在完成时记录时间，界面显示距最近一次检测经过的秒数或分钟数。单项检测列表中的 `elapsed_ms` 仍为探测耗时。两类数值独立，折叠后再次打开面板不会刷新旧结果的完成时间。

以下为独立快照模型的接口说明。实时界面直接使用 `CapabilityPanel` 的忙碌状态与检测结果，独立模型提供 `start_check()` 与 `finish_check(elapsed_ms)` 两个转换、`busy()` 标志和
`CheckButton` 的 `CheckState` 状态（`Idle`、`Busy`、`Done`，各带稳定 `code()`）：

- `start_check()`：空闲时置 `busy = true` 并把按钮置为 `Busy`，返回 `true`；已在忙碌时为空操作，
  返回 `false`，因此一次点击不会排入第二个检查。
- `finish_check(elapsed_ms)`：清除 `busy`，把调用方测得的 `elapsed_ms`（夹到 `MAX_ELAPSED_MS`）
  记为最近检查时间，按钮置为 `Done`，并按当前结果生成有界提示文本。
- 提示文本由当前结果生成，形如 `1 of 2 channels online (partially_available)`，
  受 `MAX_HINT_CHARS` 约束，可由 `check_hint()` 读取。
- 最近检查时间另有 `set_last_checked_ms(ms)`，用于在完整转换之外（例如检查被放弃或恢复时）直接设置，
  同样夹到 `MAX_ELAPSED_MS`。

## 离线原因与修复入口

总览对每个不可用通道单独显示失败原因。点击「查看设置」后展开设置区域并滚动到对应通道的提供商、地址、模型或密钥字段。未声明能力时跳到能力检测区，AI 关闭时跳到 AI 开关。该动作只定位，不修改配置或发起请求。


`offline_reason()` 仅在整体不可用时返回 `Some(OfflineReason)`：未配置时给出 `NotConfigured`，
离线时按 `Capability::ALL` 顺序取第一个失败能力的 `Failure` 映射；部分可用或全部可用时返回 `None`。
`OfflineReason` 含稳定 `code()`、有界 `detail()`（复用失败自身的 `Failure::key()`，不回显消息或密钥）
与 `fix_target()`。修复入口 `PanelArea` 取值 `Provider`、`Key`、`Url`、`Model`、`Capabilities`，
各带稳定 `code()`。

| `OfflineKind` | `code()` | `fix_target()` |
|---|---|---|
| `NotConfigured` | `not_configured` | `Capabilities` |
| `MissingName` | `missing_name` | `Provider` |
| `BadProvider` | `bad_provider` | `Provider` |
| `MissingModel` | `missing_model` | `Model` |
| `MissingKey` | `missing_key` | `Key` |
| `BadUrl` | `bad_url` | `Url` |
| `Unauthorized` | `unauthorized` | `Key` |
| `NotFound` | `not_found` | `Url` |
| `RateLimited` | `rate_limited` | `Provider` |
| `ServerError` | `server_error` | `Provider` |
| `BadResponse` | `bad_response` | `Provider` |
| `Timeout` | `timeout` | `Provider` |
| `Transport` | `transport` | `Url` |

`Failure` 到 `OfflineKind` 的映射：`Config(EmptySecret|EmptyKeyRef)` 为 `MissingKey`，
`Config(EmptyModel)` 为 `MissingModel`，`Config(EmptyName)` 为 `MissingName`，
`Config(BadBaseUrl|NotHttps|UserInfoNotAllowed)` 为 `BadUrl`，
`Config(ZeroTimeout|TimeoutTooLong|ZeroConcurrency|TooMuchConcurrency|BadCostLimit)` 为 `BadProvider`，
`Unauthorized`、`NotFound`、`RateLimited`、`Http`、`BadResponse`、`Timeout`、`Transport` 各自对应同名或
`ServerError` 等变体。

`Overview::fix_target(area)` 返回要打开的面板区域：有离线原因时取原因的目标，否则原样返回调用方传入的
`area`。

## 有界常量

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_ELAPSED_MS` | `600_000` | 最近检查时间（毫秒）上限，超出被夹到此值 |
| `MAX_DETAIL_CHARS` | `120` | 频道卡详情文本字符上限 |
| `MAX_REASON_CHARS` | `200` | 离线原因详情文本字符上限 |
| `MAX_HINT_CHARS` | `200` | 一键检查提示文本字符上限 |
| `MAX_CHANNELS` | `2` | 总览展示的频道数，等于 `ChannelId::ALL` 长度 |

所有文本截断都按字符边界进行，ASCII 与中文都不会把一个字符切成两半，也从不回显无界输入。

## 接口

| 项 | 说明 |
|---|---|
| `OverviewState` | `NotConfigured`、`PartiallyAvailable`、`AllAvailable`、`Offline`；`code()` |
| `ChannelId` | `Text`、`Image`；`ALL`、`code()`、`name_key()`、`capabilities()` |
| `ChannelStatus` | `Online`、`Offline`、`Pending`、`NotConfigured`；`code()`、`online()` |
| `ChannelCard` | 频道卡；`id()`、`status()`、`detail()`、`online()` |
| `PanelArea` | `Provider`、`Key`、`Url`、`Model`、`Capabilities`；`code()` |
| `OfflineKind` | 13 种离线性状；`code()`、`fix_target()` |
| `OfflineReason` | `new(kind, detail)`、`from_failure`（内部）、`kind()`、`code()`、`detail()`、`fix_target()` |
| `CheckState` | `Idle`、`Busy`、`Done`；`code()` |
| `CheckButton` | 一键按钮；`state()`、`code()`、`hint()`、`is_idle()`、`is_busy()`、`is_done()` |
| `Overview` | 总览本体；`from_checks`、`from_outcomes`、`outcome`、`state`、`available_count`、`total_count`、`online`、`channel_cards`、`last_checked_ms`、`set_last_checked_ms`、`busy`、`start_check`、`finish_check`、`check_button`、`check_state`、`check_hint`、`offline_reason`、`fix_target` |
| `OverviewError` | `from_outcomes` 的拒绝原因；`code()`、英文 `Display`、`std::error::Error` |

`from_checks(&CapabilityChecks)` 直接读真实容器并克隆；`from_outcomes(&[(Capability, Outcome)])`
读调用方自备的结果切片，缺失能力保持 `Unchecked`，重复能力或超过能力数的条目在构建前被拒绝。

## 错误码

`OverviewError` 的稳定短码与英文说明（固定文本，不回显任何输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `TooManyOutcomes` | `too_many_outcomes` | `too many outcomes for the capability set` |
| `DuplicateCapability` | `duplicate_capability` | `a capability appears more than once` |

## 测试

`connection_overview::tests` 共 16 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `state_from_none_configured` | 全 `Unsupported` 得未配置；计数与在线标志；两卡皆未配置；离线原因指向 `Capabilities` |
| `state_partial` | 文本在线、图像失败得部分可用；在线数 1；两卡在线/离线；无整体离线原因 |
| `state_all_available` | 全通过得全部可用；在线数为 `MAX_CHANNELS`；两卡皆在线；无离线原因 |
| `state_offline` | 两频道皆失败得离线；在线数 0；离线原因取首个失败（`Unauthorized` 指向 `Key`） |
| `channel_mapping_covers_the_documented_pair` | 两频道覆盖能力对；仅视觉通过决定文本频道、仅放大通过决定图像频道 |
| `busy_start_finish_and_double_start_no_op` | 启动置忙；忙时再启动为空操作；完成后清忙、记时间、置完成；完成后可再启动 |
| `last_checked_timestamp` | 初始为 `None`；`set_last_checked_ms` 与 `finish_check` 均写入 |
| `offline_reasons_map_to_fix_targets` | 14 种失败映射到 kind 与修复区域；`fix_target` 离线取原因、在线取传入值 |
| `check_button_state_and_hint` | 初始 `idle`；启动 `busy`；完成 `done` 且提示含在线数与状态码、受上限约束 |
| `bounded_text_is_cut_at_a_character_boundary` | 原因、卡片详情、提示分别按字符边界截到各自上限 |
| `extreme_elapsed_is_clamped` | `u64::MAX` 与 0 的极端时间被夹到上限或保留 |
| `overview_state_codes_are_stable` | 整体状态、频道状态、检查状态短码固定 |
| `error_codes_are_unique_and_non_empty` | 错误短码唯一且非空 |
| `error_display_and_trait_object` | `Display` 文本正确，可作为 `std::error::Error` |
| `no_panic_on_empty_checks` | 空检查集、空结果切片不 panic；重复与超量被拒 |
| `from_outcomes_maps_real_outcomes` | 由真实 `Outcome` 构建：部分可用、图像卡详情为 `conn.cap_err_not_found`、缺失能力为 `Unchecked` |

## 界面和调度验证

- `cargo test -p tracedraw --lib connection_overview::tests` 验证独立模型。
- `cargo test -p tracedraw --lib overview_` 覆盖配置和检测分离、折叠状态下隐私保护、手动点击、修复目标、排队顺序、密钥及配置变更、关闭 AI 再开启和关闭助手。模拟通道结果，不需要真实凭据。
- `cargo test -p tracedraw --lib ui_pr354_shots` 使用英文和简体中文，在 180、260、340 像素宽度下检查未配置、未检测、部分可用、全部可用和离线状态，以及总览内容宽度与敏感信息隔离。
- 手动复核可在缺少模型的虚构配置上点击「查看设置」，检查设置区域是否展开并显示对应通道的模型字段。关闭 AI 后复核一键检测禁用且跳转指向开关。无需连接真实服务。

本说明列出验证入口。实际执行结果和截图见 PR 验证记录。离线回归不覆盖真实服务商响应、计费或实际生成效果。

## 可回退方法

回退本 PR 的合并提交，恢复原连接总览、单项检查和语言包。没有新增持久化设置或密钥存储，无需迁移用户数据。
