# E113 模型对比模式（Issue #429）

- 日期：2026-12-28
- 基线：`origin/main` `c99dc94`
- 分支：`feat/e113-model-compare`
- 实现：`apps/tracedraw/src/ai_model_compare.rs`（纯逻辑，不依赖界面、语言包、网络、时钟、线程、文件系统或环境变量，wasm32 安全）
- 规格来源：Issue #429「【开发任务】E113 模型对比模式」与任务书

## 目标与范围

提供 A/B 对比模式：同一提示词用两个模型各生成一组并排展示，标注模型名与参数差异，可任选一侧继续。

本模块只实现这一模式的纯逻辑模型，范围如下：

- 一条共享提示词加两侧（`Side::A`、`Side::B`），每侧带模型名、有界参数表、服务就绪标志与有界结果 id 列表。
- 两侧并排标注：每侧生成确定性的标签文本（模型名加参数摘要），长度有界。
- 参数差异：报告两侧取值不同的参数，同时给出两侧的值，顺序确定，条数有界。
- 选择一侧继续：只改会话的「已选择一侧」，对另一侧不做任何改动。
- 仅就绪服务可用：启动或选择未就绪的一侧会被拒绝，并给出具体原因；模块同时给出每一侧是否可用以及不可用的原因。
- 模式切换状态记忆：关闭再打开对比模式，记住上次选择的一侧与两侧配置；打开时若上次选择的一侧已不可用，按确定规则回退。
- 全部输入有界：超长文本、控制字符、重复参数键、重复结果 id 一律拒绝。

不在本模块范围内：面板绘制、并排布局的渲染测试、语言包条目与截图，这些由后续 PR 负责。

## 模块边界与分工

`apps/tracedraw/src/ai_model_compare.rs` 只提供规则与状态，不读写文件、不取时钟、不启动线程或网络请求、不接触绘图文档，也不持有任何密钥字段（模块内不存在 key 之类的字段）。

后续界面侧（本次未改）的分工：

- 面板读取 `CompareSession::labels()` 或 `CompareSession::side_label(side)` 绘制两侧标题。
- 面板读取 `CompareSession::param_diffs()` 绘制参数差异行。
- 面板读取 `CompareSession::availability()` 决定哪一侧可点，并显示不可用原因。
- 用户点击某一侧时调用 `CompareSession::choose(side)`；真正发起请求前用 `CompareSession::start(side)` 或 `CompareSession::start_chosen()` 取出 `RunRequest`。
- 服务返回结果后调用 `CompareSession::add_result(side, id)` 记账。
- 切换对比模式开关时调用 `CompareSession::turn_off()` 与 `CompareSession::turn_on()`。
- 服务就绪状态变化时调用 `CompareSession::set_ready(side, ready)`。

本模块不直接修改绘图文档：把某一侧的结果放进画布仍走既有的命令与引擎路径。

## 公开接口

| 项 | 说明 |
|---|---|
| 常量 | `MAX_PROMPT_CHARS = 2000`、`MAX_NAME_CHARS = 80`、`MAX_PARAM_KEY_CHARS = 40`、`MAX_PARAM_VALUE_CHARS = 120`、`MAX_PARAMS = 16`、`MAX_RESULTS_PER_SIDE = 16`、`MAX_RESULT_ID_CHARS = 64`、`MAX_LABEL_CHARS = 240`、`MAX_DIFFS = MAX_PARAMS * 2 = 32`、`MAX_SIDES = 2` |
| `Side` | `A`、`B`；`ALL`、`id()`（`a` / `b`）、`label_key()`（`ai.compare.side_a` / `ai.compare.side_b`）、`other()`、`from_id(&str) -> Result<Side, CompareError>` |
| `Param` | `new(key, value) -> Result<Param, CompareError>`；`key()`、`value()`（均为裁剪后的值） |
| `SideState` | `new(model, params, ready) -> Result<SideState, CompareError>`、`from_pairs(model, &[(&str, &str)], ready)`；`model()`、`params()`、`param(key) -> Option<&str>`、`is_ready()`、`results()`、`result_count()`、`summary()` |
| `ParamDiff` | `key()`、`value_a() -> Option<&str>`、`value_b() -> Option<&str>`、`is_missing_on_one_side()` |
| `UnavailableReason` | `ServiceNotReady`；`code()` = `service_not_ready`，英文 `Display` |
| `SideAvailability` | `side()`、`available()`、`reason()`、`reason_code() -> Option<&'static str>` |
| `RunRequest` | `side()`、`prompt()`、`model()`、`params()` |
| `CompareSession` | `new(prompt, side_a, side_b)`；`prompt()`、`is_enabled()`、`chosen()`、`side(side)`、`side_label(side)`、`labels()`、`is_usable(side)`、`side_availability(side)`、`availability()`、`param_diffs()`、`choose(side) -> Result<Side, CompareError>`、`start(side) -> Result<RunRequest, CompareError>`、`start_chosen()`、`add_result(side, id)`、`configure(side, model, params)`、`set_ready(side, ready)`、`turn_off()`、`turn_on() -> Option<Side>` |
| `CompareError` | 类型化拒绝；`code(&self) -> &'static str`、固定英文 `Display`、`std::error::Error` |

错误码与固定英文说明（从不回显输入文本）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `UnknownSide` | `unknown_side` | `unknown side id` |
| `EmptyPrompt` | `empty_prompt` | `the prompt is empty` |
| `PromptTooLong` | `prompt_too_long` | `the prompt is above the character limit` |
| `PromptControlChar` | `prompt_control_char` | `the prompt holds a control character` |
| `EmptyModelName` | `empty_model_name` | `the model name is empty` |
| `ModelNameTooLong` | `model_name_too_long` | `the model name is above the character limit` |
| `ModelNameControlChar` | `model_name_control_char` | `the model name holds a control character` |
| `EmptyParamKey` | `empty_param_key` | `a parameter key is empty` |
| `ParamKeyTooLong` | `param_key_too_long` | `a parameter key is above the character limit` |
| `ParamKeyControlChar` | `param_key_control_char` | `a parameter key holds a control character` |
| `EmptyParamValue` | `empty_param_value` | `a parameter value is empty` |
| `ParamValueTooLong` | `param_value_too_long` | `a parameter value is above the character limit` |
| `ParamValueControlChar` | `param_value_control_char` | `a parameter value holds a control character` |
| `TooManyParams` | `too_many_params` | `the side holds too many parameters` |
| `DuplicateParamKey` | `duplicate_param_key` | `a parameter key is used twice` |
| `EmptyResultId` | `empty_result_id` | `a result id is empty` |
| `ResultIdTooLong` | `result_id_too_long` | `a result id is above the character limit` |
| `ResultIdControlChar` | `result_id_control_char` | `a result id holds a control character` |
| `DuplicateResultId` | `duplicate_result_id` | `a result id is used twice` |
| `TooManyResults` | `too_many_results` | `the side holds too many result ids` |
| `SideUnavailable(UnavailableReason)` | `side_unavailable` | `side unavailable: <原因 Display>` |
| `ModeOff` | `mode_off` | `compare mode is off` |
| `NoSideChosen` | `no_side_chosen` | `no side is chosen to continue with` |

## 架构说明

会话由 `CompareSession` 持有：一条共享提示词、两侧 `SideState`、`enabled`（对比模式开关）与 `chosen: Option<Side>`。两侧以两个独立字段保存，取用与修改都通过 `side_ref` / `side_mut` 的 `match` 完成，不做任何下标访问，因此从结构上保证「改一侧不会碰另一侧」。

规则要点：

- 文本校验顺序固定为三步：先裁剪（`trim`），裁剪后为空报空错误；再查控制字符；最后查字符数上界。错误只带固定英文文案，不回显输入。
- 参数差异用 `BTreeMap<String, (Option<String>, Option<String>)>` 汇总两侧取值，迭代顺序即按键升序，因此差异顺序确定。两侧取值相同（含两侧都没有的情况）不报告；只有一侧持有时另一侧为 `None`。条数用 `MAX_DIFFS` 截断，而两侧各最多 `MAX_PARAMS` 个键，键的并集不会超过 `MAX_DIFFS`。
- 可用性只由服务就绪决定：`SideAvailability` 为 `available` 与 `reason` 的一对，`reason_code()` 给出稳定短码。
- 模式记忆：`turn_off()` 只改 `enabled`，不动 `chosen` 与两侧配置；`turn_on()` 用 `resolve_choice()` 重新确定选择。`resolve_choice()` 的规则是：记住的一侧仍可用则保持；否则另一侧可用则回退到另一侧；两侧都不可用或此前没有选择则不选任何一侧。
- `set_ready(side, ready)` 在对比模式打开时，若已选一侧变为不可用则立即按同一规则回退；对比模式关闭时不动记忆，交给下一次 `turn_on()` 处理。
- `choose` 与 `start` 都先判模式开关（关则 `ModeOff`），再判该侧可用性（不可用则 `SideUnavailable`）；`start_chosen` 在没有选择时报 `NoSideChosen`。
- `configure(side, model, params)` 保留该侧就绪标志，替换模型名与参数，并清空该侧旧配置下产生的结果；另一侧不受影响。
- `add_result(side, id)` 先判重复 id 再判列表已满，两种拒绝都不改动任何一侧。

## 数据说明

- 提示词：裁剪后最多 `MAX_PROMPT_CHARS` 字符，不含控制字符。
- 模型名：裁剪后最多 `MAX_NAME_CHARS` 字符。
- 参数：键裁剪后最多 `MAX_PARAM_KEY_CHARS` 字符，值最多 `MAX_PARAM_VALUE_CHARS` 字符；每侧最多 `MAX_PARAMS` 个，键在一侧内唯一（两侧之间可以同名）。
- 结果 id：裁剪后最多 `MAX_RESULT_ID_CHARS` 字符；每侧最多 `MAX_RESULTS_PER_SIDE` 个，id 在一侧内唯一。
- 侧标签：`"{id}: {模型名} | {键}={值}, {键}={值}"`，无参数时只有模型名；整行按字符边界截断到 `MAX_LABEL_CHARS`。
- 状态类型：`Side`、`UnavailableReason`、`SideAvailability`、`CompareError` 均可 `Copy`；`Param`、`SideState`、`ParamDiff`、`RunRequest`、`CompareSession` 持有 `String` / `Vec`。
- 模块不含任何密钥、令牌或凭据字段；测试只用明显伪造的值。

## 测试

`ai_model_compare::tests` 共 20 项，全部纯逻辑、确定性，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `side_ids_and_label_keys_are_stable` | 两侧 id、标签键、`other()`、`from_id` 往返与未知 id 拒绝 |
| `a_session_builds_from_a_prompt_and_two_sides` | 合法输入建会话：提示词、开关、两侧模型名、参数、就绪、空结果 |
| `an_invalid_prompt_is_refused` | 空提示词、超长提示词、含控制字符提示词、边界值与裁剪 |
| `an_invalid_model_name_is_refused` | 空模型名、超长模型名、含控制字符模型名、边界值与裁剪 |
| `parameters_are_checked_bounded_and_unique` | 键值空值、控制字符、上界、裁剪、重复键、参数条数上界 |
| `side_labels_are_deterministic_and_bounded` | 两侧标签文本固定且可重复，参数缺省与超长输入仍在界内 |
| `param_diffs_report_both_values_in_key_order` | 差异按键升序、两侧取值齐全、单侧持有标 `None`、相同参数不报告 |
| `equal_sides_report_no_difference` | 两侧完全相同与两侧都无参数时差异为空 |
| `param_diffs_are_bounded` | 两侧各满参数且键全不同时条数恰为 `MAX_DIFFS` |
| `choosing_a_side_leaves_the_other_side_untouched` | 选择一侧后另一侧结构相等且 `Debug` 文本逐字节相同 |
| `results_and_configuration_of_one_side_leave_the_other_alone` | 加结果、置未就绪、改配置只影响本侧，另一侧逐字节不变 |
| `an_unready_service_cannot_be_started_or_chosen` | 未就绪一侧的 `choose` / `start` 被拒并带原因，就绪一侧正常 |
| `availability_reports_every_side_and_why_not` | 可用性按 A、B 顺序报告，含原因与原因短码，随服务状态变化 |
| `turning_the_mode_off_and_on_remembers_the_choice_and_the_sides` | 关模式后选择与配置保留、再打开恢复；关模式时拒绝选择与启动 |
| `turning_the_mode_on_falls_back_when_the_remembered_side_is_unusable` | 关模式期间记住的一侧失效后再打开，确定性回退到另一侧或无选择 |
| `a_chosen_side_that_becomes_unusable_falls_back_at_once` | 模式打开时已选一侧失效立即回退，两侧都失效则无选择，服务恢复后可再选 |
| `result_ids_are_checked_bounded_and_unique` | 结果 id 的空值、控制字符、上界、裁剪、重复与条数上界，拒绝不影响另一侧 |
| `error_codes_are_unique_and_stable` | 23 个错误码取值固定、非空、全为小写加下划线且互不重复 |
| `error_messages_are_fixed_english_and_never_echo_input` | 固定英文文案、`std::error::Error`、装箱为 `dyn Error`、拒绝不回显输入 |
| `extreme_inputs_never_panic` | 空文本、超长文本、全部控制字符、各类上界输入均不 panic 且结果仍在界内 |

## 未接入界面的说明

本模块目前只有 `apps/tracedraw/src/lib.rs` 中的一行 `mod ai_model_compare;` 注册，文件开头带 `#![allow(dead_code)]`，没有任何调用方，因此它不影响现有行为。

后续接入需要做的事（不在本次改动内）：

- 面板绘制两侧并排区域，读取 `labels()` / `side_label()` 与 `param_diffs()`。
- 把 `availability()` 的原因短码映射到语言包条目；`Side::label_key()` 的 `ai.compare.side_a` / `ai.compare.side_b` 需要在语言表中补齐。
- 用 `RunRequest` 发起两次生成请求，用 `add_result` 记账。
- 并排布局的渲染测试与截图。

验收条目「两组结果并排且标注清晰」「选择不影响另一侧」「仅就绪服务可用」「切换模式状态记忆」在本模块内已有对应测试；「渲染测试覆盖并排布局」与语言包、截图留待后续 PR。

## 回退步骤

本模块不写任何文件、不改任何既有状态，回退只需两步：

1. 删除 `apps/tracedraw/src/ai_model_compare.rs`。
2. 删除 `apps/tracedraw/src/lib.rs` 中的那一行 `mod ai_model_compare;`。

文档 `docs/fangcun/e113-model-compare.md` 可一并删除。没有需要迁移的数据，也没有依赖它的调用方。
