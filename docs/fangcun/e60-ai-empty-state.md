# E60 AI 生图空状态与引导卡模型（Issue #277）

- 日期：2026-12-27
- 基线：`origin/main` `d219e2a`
- 分支：`feat/e60-ai-empty-state`
- 实现：`apps/tracedraw/src/ai_empty_state.rs`（纯逻辑，不依赖界面、语言包、网络、时钟、线程、文件系统或环境变量，wasm32 安全）
- 规格来源：Issue #277「AI 生图空状态与引导卡」与任务书

## 范围与边界

本模块是 AI 生图面板「空状态引导卡」背后的纯模型。面板在无法出图时（未配置供应商、提示词为空、
本次无结果、或首次使用）不应显示空白页，而应显示一张引导卡。模块只回答四个问题：为什么空、
卡片标题用哪个键、按原因给哪些引导要点、按顺序给哪些快捷操作及其可用性。

模块不涉及界面、不涉及语言包，也不改动现有 AI 面板。它只携带每个引导要点的有界英文文案，
外加宿主用来查本地化文本的 i18n 键；宿主负责绘制卡片并读取这些规则，本模块只拥有卡片背后的模型。

所有字符串在存入前都在字符边界处截断到固定上限，因此调用方不会保存无界文本，模型也从不回显
被拒绝的值所指向的内容。

## 原因 `EmptyReason`

`from_facts` 只在面板「非空」时返回 `None`，其余情况给出下列原因之一。每个原因有稳定短码。

| 原因 | `code()` | 含义 |
|---|---|---|
| `NoProvider` | `no_provider` | 尚未配置 AI 供应商 |
| `NoPrompt` | `no_prompt` | 供应商就绪但提示词为空 |
| `NoResults` | `no_results` | 有提示词但本次运行没有结果 |
| `FirstUse` | `first_use` | 面板首次打开 |

`EmptyReason::ALL` 固定按上表顺序给出四种原因，供表格与测试使用。

## 事实与选取规则 `Facts` / `from_facts`

`Facts { provider_configured, prompt_empty, results_empty, first_use }` 由宿主在每次询问前从
面板实时状态填入，模型自身不保存任何事实。`Facts::ready()` 给出「已就绪」的一份事实
（供应商已配置、提示词非空、有结果）。

`EmptyState::from_facts(&Facts) -> Option<EmptyState>` 的判定：

1. 先判定就绪：`provider_configured && !prompt_empty && !results_empty` 为真时返回 `None`，
   即面板非空、不需要引导卡。
2. 未就绪时按优先级选取原因：
   - `first_use` 为真：`FirstUse`（首次使用在面板为空时优先于其它原因）。
   - 否则未配置供应商：`NoProvider`。
   - 否则提示词为空：`NoPrompt`。
   - 否则：`NoResults`（此处必然是有供应商、有提示词、无结果）。

该优先级保证每个事实组合都恰好落到一个原因或 `None`，覆盖全部 16 种布尔组合而不 panic。

## 引导要点 `GuidePoint`

`GuidePoint { title, body, title_key, body_key }`：一个有界标题、一个有界正文和它们的 i18n 键。
字段私有，通过 `GuidePoint::new(title, body, title_key, body_key) -> Result<GuidePoint, EmptyStateError>`
构建并校验边界；另有 `title()`、`body()`、`title_key()`、`body_key()` 访问器。

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_GUIDE_POINTS` | `3` | 单张卡片最多携带的引导要点数 |
| `MAX_TITLE_CHARS` | `80` | 标题字符上限 |
| `MAX_BODY_CHARS` | `240` | 正文字符上限 |
| `MAX_KEY_CHARS` | `96` | i18n 键字符上限 |

每个原因给出固定顺序的引导要点（经 `cap_guides` 截断到 `MAX_GUIDE_POINTS`）：

| 原因 | 引导要点（标题） |
|---|---|
| `NoProvider` | 配置供应商 / 从示例开始 |
| `NoPrompt` | 撰写提示词 / 打开预设 |
| `NoResults` | 再试一次 / 更换措辞 |
| `FirstUse` | 欢迎使用 AI 绘图 / 选择供应商 / 从示例开始 |

内置要点的文案为英文占位，已含在字符上限内；i18n 键形如
`ai.empty.guide.<reason>.<slug>.title` 与 `.body`，均非空。

## 快捷操作 `QuickAction` / `QuickActionOffer`

`QuickAction` 有四个稳定短码与固定展示顺序（`QuickAction::ALL`）：

| 操作 | `code()` | `label_key()` |
|---|---|---|
| `ConfigureProvider` | `configure_provider` | `ai.empty.action.configure_provider` |
| `OpenPresets` | `open_presets` | `ai.empty.action.open_presets` |
| `InsertExample` | `insert_example` | `ai.empty.action.insert_example` |
| `Start` | `start` | `ai.empty.action.start` |

`QuickAction::available_for(reason) -> bool` 给出可用性矩阵：

| 操作 | `NoProvider` | `NoPrompt` | `NoResults` | `FirstUse` |
|---|---|---|---|---|
| `ConfigureProvider` | 是 | 否 | 否 | 是 |
| `OpenPresets` | 否 | 是 | 是 | 是 |
| `InsertExample` | 是 | 是 | 是 | 是 |
| `Start` | 否 | 否 | 是 | 否 |

`EmptyState::quick_actions()` 按 `QuickAction::ALL` 顺序返回 `&[QuickActionOffer]`，每个
`QuickActionOffer { action, available }` 用 `action()` 与 `available()` 读取。不可用的操作仍按序
列出，宿主可置灰或隐藏，但用户不能触发。

## 接口

| 项 | 说明 |
|---|---|
| `EmptyReason` | 四原因；`code`、`from_code`、`title_key`、`guide_points`、`ALL` |
| `GuidePoint` | 引导要点；`new`、`title`、`body`、`title_key`、`body_key` |
| `QuickAction` | 四操作；`code`、`from_code`、`label_key`、`available_for`、`ALL` |
| `QuickActionOffer` | 一项操作及其可用性；`action`、`available` |
| `Facts` | 事实快照；字段与 `ready()` |
| `EmptyState` | 卡片模型；`from_facts`、`reason`、`title_key`、`guide_points`、`quick_actions` |
| `EmptyStateError` | 类型化拒绝；`code`、英文 `Display`、`std::error::Error`、`ALL` |

`EmptyState::title_key()` 委托给 `EmptyReason::title_key()`，返回 `&'static str`。

## 错误码 `EmptyStateError`

稳定短码与英文固定说明（不回显任何输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `UnknownReason` | `unknown_reason` | `the code names no empty reason` |
| `UnknownAction` | `unknown_action` | `the code names no quick action` |
| `EmptyTitle` | `empty_title` | `the guide title is empty` |
| `TitleTooLong` | `title_too_long` | `the guide title is longer than the allowed maximum` |
| `BodyTooLong` | `body_too_long` | `the guide body is longer than the allowed maximum` |
| `EmptyKey` | `empty_key` | `the i18n key is empty` |
| `KeyTooLong` | `key_too_long` | `the i18n key is longer than the allowed maximum` |
| `GuidePointsTooMany` | `guide_points_too_many` | `there are more guide points than the allowed maximum` |

`EmptyReason::from_code` 未知码返回 `UnknownReason`，`QuickAction::from_code` 未知码返回
`UnknownAction`；`GuidePoint::new` 越界返回对应错误。八个短码唯一且非空，`Display` 文本固定，
可作为 `std::error::Error` 使用。

## 测试

`ai_empty_state::tests` 共 16 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `reason_selection_no_provider` | 未配置供应商且非首次使用时选取 `NoProvider` |
| `reason_selection_first_use` | 首次使用选取 `FirstUse`；首次使用优先于其它原因 |
| `reason_selection_no_prompt` | 有供应商且提示词为空时选取 `NoPrompt` |
| `reason_selection_no_results` | 有供应商、有提示词、无结果时选取 `NoResults` |
| `no_empty_state_when_ready` | 就绪事实返回 `None`；首次使用不掩盖就绪面板 |
| `guide_points_per_reason` | 每个原因要点非空、不超 `MAX_GUIDE_POINTS`、标题正文与键有界 |
| `guide_points_match_state_and_are_ordered` | 状态携带的要点与按原因生成的要点一致 |
| `guide_point_new_bounds` | `GuidePoint::new` 的标题/正文/键上限与空值拒绝 |
| `quick_actions_order_and_availability` | 顺序等于 `ALL`，可用性与 `available_for` 一致 |
| `quick_action_availability_matrix` | 四个操作在各原因下的可用性 |
| `reason_and_action_codes_unique` | 原因与操作短码唯一、`from_code` 往返、标签键非空 |
| `title_keys_non_empty_and_unique` | 四个标题键非空且唯一 |
| `unknown_codes_refused` | 未知原因码与未知操作码被拒 |
| `error_codes_unique_and_non_empty` | 八个错误短码唯一且非空 |
| `error_display_and_error_trait` | `Display` 文本正确；可作 `std::error::Error` |
| `extreme_facts_never_panic` | 16 种事实组合与超大文本全部不 panic |

## 集成计划（后续）

本次只交付纯逻辑模型。后续在 AI 生图面板接入时：

1. 由宿主根据面板实时状态构造 `Facts`，调用 `EmptyState::from_facts`；`Some` 时渲染引导卡，
   `None` 时按原样显示结果区。接入只读取模型，不直接改写文档。
2. 引导卡需要约 24 个语言键：每个原因一个标题键、每个引导要点的标题键与正文键、每个快捷操作
   的标签键，纳入 i18n 表（见 `docs/i18n.md`），按 `docs/behavior/` 补一页行为说明。
3. 卡片与相关的界面截图随后续界面 PR 一并交付；本次不改动 AI 面板与语言包。

## CI 说明

- 本地验证：`cargo test -p tracedraw --lib ai_empty_state` 运行上述 16 项测试。
- 静态检查：`cargo clippy --workspace` 与 `cargo build -p tracedraw` 需保持零告警，工具链固定
  `1.97.0`；模块为纯逻辑，`wasm32-unknown-unknown` 目标应可编译。

## 回退

撤销本 PR 的合并提交即可。纯新增模块，无迁移配置、无修改服务、无清理数据。
