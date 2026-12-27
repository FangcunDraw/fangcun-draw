# E90 首次运行引导浮层规则（Issue #307）

- 日期：2026-12-27
- 基线：`origin/main` `0c1bd0f`
- 分支：`feat/e90-onboarding`
- 实现：`apps/tracedraw/src/onboarding.rs`（纯逻辑，不依赖界面、语言包、时钟、文件系统、环境、进程或网络）
- 规格来源：Issue #307「首次运行引导浮层」与任务书

## 范围与边界

本模块只承载首次运行引导浮层背后的规则：步骤顺序、当前步骤、条件步骤的显示或跳过、进度、
完成与全部跳过、以及从头重放。界面绘制、窗口开关、文案与语言包都由宿主负责，不在本模块内，
也不改动任何欢迎页。

模块不触碰文档，不读文件、时钟、环境、网络或线程，因此同一份代码在桌面构建与浏览器
构建（`wasm32-unknown-unknown`）下都能编译。宿主一次性构建步骤并交给 `Onboarding::from_steps`，
随后随用户操作调用状态方法；每个方法只返回普通值或固定错误。

## 步骤字段与边界

| 项 | 说明 | 边界 |
|---|---|---|
| `StepId` | 稳定的步骤 id，如 `welcome`、`first_shape`；两端去空白 | 非空，字符数不超过 `MAX_ID_CHARS = 64`，仅含字母、数字与分隔符 `.`、`-`、`_` |
| `title` | 步骤标题，两端去空白 | 非空，字符数不超过 `MAX_TITLE_CHARS = 80` |
| `body` | 步骤正文，两端去空白 | 字符数不超过 `MAX_BODY_CHARS = 320`，可为空 |
| `skippable` | 是否允许 `skip_step` 跳过 | 布尔 |
| `requires` | 可选条件，`Option<Requirement>`；为空表示始终显示 | `DocumentOpen`、`SelectionPresent`、`CapabilityAvailable` |

一次引导至少 1 步、最多 `MAX_STEPS = 12` 步；同一引导内所有 `StepId` 必须唯一。

`Requirement` 对照调用方提供的 `Facts` 判定是否满足：

| `Requirement` | `id()` | 满足条件（`Facts` 字段为真） |
|---|---|---|
| `DocumentOpen` | `document_open` | 有图档打开 |
| `SelectionPresent` | `selection_present` | 存在选中对象 |
| `CapabilityAvailable` | `capability_available` | 该步骤介绍的能力可用 |

`Facts` 为纯数据：`document_open`、`selection_present`、`capability_available` 三个布尔，
`Facts::all()` 全为真，`Facts::none()` 全为假，默认全假；`meets()` 把某个 `Requirement` 映射到对应字段。

## 条件规则

- 无 `requires` 的步骤始终可见；有 `requires` 的步骤仅在其条件于当前 `Facts` 下满足时可见。
- `current(facts)` 返回自当前游标起、第一个可见的步骤，因此未满足条件的步骤不会被当作当前步骤交给宿主。
- `next(facts)` 顺序前进时，单次遍历就跨过所有条件未满足的步骤，落到下一个可见步骤；到末尾则完成。
  该遍历对每一步最多访问一次，确定且不会死循环。
- `back(facts)` 顺序后退时同样只落在可见步骤上；从完成态后退回到最后一个可见步骤；已在首个可见步骤则停留不动。
- 全部步骤条件都不满足时，`current` 立刻返回 `None`，`next` 立刻完成，`back` 与 `skip_step` 都保持有界、不 panic。

## 状态机

| 操作 | 当前状态 | 结果 |
|---|---|---|
| `from_steps`（非空、唯一、不超上限） | 新建 | 游标 0，未完成 |
| `current(facts)` | 未完成且存在可见步骤 | 返回首个可见步骤 |
| `current(facts)` | 完成或其后无可见步骤 | 返回 `None` |
| `next(facts)` | 未完成，之后有可见步骤 | 游标移到下一个可见步骤 |
| `next(facts)` | 未完成，之后无可见步骤 | 完成，游标置末 |
| `next(facts)` | 已完成 | 不变 |
| `back(facts)` | 之前存在可见步骤 | 游标退到前一个可见步骤，置未完成 |
| `back(facts)` | 之前无可见步骤 | 游标停在 0，置未完成 |
| `skip_step(facts)` | 当前步骤可跳过 | 同 `next(facts)` 前进 |
| `skip_step(facts)` | 当前步骤不可跳过 | `Err(StepNotSkippable)`，状态不变 |
| `skip_step(facts)` | 无当前步骤 | `Err(NoCurrentStep)`，状态不变 |
| `finish()` | 任意 | 完成，游标置末 |
| `skip_all()` | 任意 | 完成，游标置末 |
| `replay()` | 任意 | 游标 0，未完成 |

`progress()` 返回游标除以总步数的分数（`index / total`，夹在 `0.0..=1.0`）：新建为 `0.0`，完成为 `1.0`。

## 接口

| 项 | 说明 |
|---|---|
| `MAX_STEPS` | 最多步数，`12` |
| `MAX_TITLE_CHARS` | 标题最多字符数，`80` |
| `MAX_BODY_CHARS` | 正文最多字符数，`320` |
| `MAX_ID_CHARS` | `StepId` 最多字符数，`64` |
| `StepId` | `new(impl Into<String>) -> Result<StepId, OnboardingError>`、`as_str()`，实现 `Display` |
| `Requirement` | `ALL`、`id()`、`is_met(&Facts)`；三个枚举值见上表 |
| `Facts` | `document_open` / `selection_present` / `capability_available`；`all()`、`none()`、`meets(Requirement)` |
| `OnboardingStep` | `new(id, title, body, skippable, requires) -> Result<..>`、`is_displayable(&Facts)`；字段 `id`、`title`、`body`、`skippable`、`requires` |
| `Onboarding` | `from_steps(Vec<OnboardingStep>)`、`current(&Facts)`、`progress()`、`next(&Facts)`、`back(&Facts)`、`skip_step(&Facts)`、`finish()`、`skip_all()`、`is_complete()`、`replay()`、`steps()` |
| `OnboardingError` | `ALL`、`code()`，英文 `Display`，实现 `std::error::Error` |

## 错误码

| `OnboardingError` | `code()` | 说明 |
|---|---|---|
| `InvalidStepId` | `invalid_step_id` | 空白 id、超长 id，或含字母数字与 `.` `-` `_` 之外字符 |
| `EmptyTitle` | `empty_title` | 标题去空白后为空 |
| `TitleTooLong` | `title_too_long` | 标题超过 `MAX_TITLE_CHARS` |
| `BodyTooLong` | `body_too_long` | 正文超过 `MAX_BODY_CHARS` |
| `NoSteps` | `no_steps` | 引导步骤为空 |
| `TooManySteps` | `too_many_steps` | 步骤超过 `MAX_STEPS` |
| `DuplicateStepId` | `duplicate_step_id` | 同一次引导内 id 重复 |
| `StepNotSkippable` | `step_not_skippable` | 试图跳过不可跳过的步骤 |
| `NoCurrentStep` | `no_current_step` | 无当前步骤时执行步骤操作 |

九个错误码唯一且稳定；`Display` 为固定英文，不回显用户输入；实现 `std::error::Error` 且 `source()` 为 `None`。

## 测试

`onboarding::tests` 共 19 项，全部纯内存构造，不联网、不读时钟、不访问文件：

- 步骤校验：合法 id 与标题、`InvalidStepId`、`EmptyTitle`、去空白行为。
- 边界：标题与正文恰好达到上限可接受，超出分别报 `TitleTooLong` / `BodyTooLong`。
- 构造错误：空步骤 `NoSteps`、超过上限 `TooManySteps`、重复 id `DuplicateStepId`。
- 初始步骤为首步、`progress` 为 0。
- 前进到末尾并完成，重复 `next` 幂等。
- 条件未满足时 `next` 一步跨过；条件满足时显示该步。
- `back` 退到前一可见步骤、从完成态退到最后一步、首步停留。
- `skip_step` 仅跳可跳过步骤，不可跳过报 `StepNotSkippable`，无当前步骤报 `NoCurrentStep`。
- `finish` / `skip_all` 完成且进度为 1。
- `progress` 分数（0、0.25、0.5、0.75、1）。
- `replay` 回到起点。
- `Requirement` 逐项对照 `Facts` 评估，`ALL` 长度与 `id()` 稳定。
- 错误码唯一且为小写蛇形。
- `Display` 固定英文、实现 `std::error::Error`。
- 全部步骤条件都不满足时不循环、不 panic、立刻完成。

## 集成计划

1. 宿主在引导界面启动时用本地化文案构建 `Vec<OnboardingStep>`（含各步 `requires`），调用 `Onboarding::from_steps`。
2. 每帧根据当前编辑器状态组装 `Facts`，用 `current(&facts)` 取要显示的步骤，用 `progress()` 画进度条。
3. 点击「下一步」调用 `next(&facts)`，点击「上一步」调用 `back(&facts)`，「跳过本步」调用 `skip_step(&facts)`，
   「完成」调用 `finish()`，「关闭」调用 `skip_all()`；在设置里「重新查看引导」时调用 `replay()`。
4. 文案仍走 i18n 表，本模块不引入任何硬编码界面字符串。

## CI 说明

本模块为纯逻辑，不含 `fs` / `env` / `process` / 时钟 / 线程 / 网络调用，可随 `wasm32` 构建。
合并前由 CI 运行 `cargo test -p tracedraw --lib onboarding` 与工作区 `cargo test --workspace`，
并在固定工具链 1.97.0 上保持 clippy 无警告。本次提交未在本地运行 cargo。

## 回退

若需回退，撤销对应合并提交即可。本改动只新增一个独立模块、`lib.rs` 中一行 `mod onboarding;`
与本说明文件，不触及欢迎页或其它状态，撤销后无残留引用需要清理。
