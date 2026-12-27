# E07 AI 生图参数选择（Issue #177）

- 日期：2026-12-27
- 基线：`origin/main` `d219e2a`
- 分支：`feat/e07-generation-controls`
- 实现：`apps/tracedraw/src/generation_controls.rs`（新增，纯逻辑）
- 规格来源：Issue #177「AI 生图参数选择」与任务书

## 范围与边界

本模块是一个参数选择状态机：它只负责选择并校验一次 AI 生图请求要用的参数，即模式
（`single` / `batch` / `rounds`）、数量 `quantity`、每轮张数 `per_round` 与轮数 `rounds`，
并推导出本次请求的最终张数。它只回答「这次请求会用哪些数字、这些数字是否可接受」，
不涉及界面、网络、时钟、线程、文件系统与环境变量，因此 wasm32 安全、可独立测试。

本次为草稿交付，范围严格限定为三个文件：本模块、`lib.rs` 中的一行 `mod generation_controls;`、
以及本文档。**不修改生图面板**（`ai_image.rs` / `ui/ai_generate_docker.rs` 等），**不新增任何语言包键**。

### 与 `ai_progress` 的关系（避免重复）

`sibling` 模块 `apps/tracedraw/src/ai_progress.rs`（E61）已经存在，它是**运行开始之后**的进度状态机：
记录已完成几张、在哪一轮第几张、是否结束。本模块 `generation_controls` 是**运行开始之前**的
参数选择：只挑选并校验计划本身，不记录任何进度计数。

两者职责正交，不重复：

- `GenerationControls::validate()` 产出的 `ValidatedControls` 可直接映射为
  `ai_progress::ProgressConfig::new(rounds, per_round)`，把「计划」交给「进度」。
- 本模块不引入 `ai_progress` 的类型，保持解耦；接入方按 `ValidatedControls::rounds()` 与
  `ValidatedControls::per_round()` 构造 `ProgressConfig` 即可。
- 边界常量 `MAX_PER_ROUND`、`MAX_ROUNDS` 与 `ai_progress` 的取值一致（16 与 64），
  使计划与进度口径统一。

### 关于 `ImageSizeOption`

任务允许「若有需要」加入 `ImageSizeOption`。本次**未加入**：现有 `ai_image::ImageResolution`
（1K/2K/4K）与 `Aspect`（比例）已覆盖尺寸与比例，且 `GenerationControls` 的结构固定为
`{ mode, quantity, per_round, rounds }` 不含尺寸字段，单列一个尺寸枚举会与既有类型重复且无人使用，
属于多余的死代码，故省略。

## 模式与推导表

`GenerationControls` 有四个字段：`mode`、`quantity`、`per_round`、`rounds`。不同模式只用其中
一部分字段，其余字段被忽略，`validate()` 按模式返回有效值。

| 模式 | 使用字段 | 有效 `quantity` | 有效 `per_round` | 有效 `rounds` | `total_images()` |
|---|---|---|---|---|---|
| `Single` | 无（忽略三个数字） | `1` | `1` | `1` | `1` |
| `Batch` | `quantity` | `quantity` | `quantity` | `1` | `quantity` |
| `Rounds` | `per_round`、`rounds` | `rounds * per_round` | `per_round` | `rounds` | `rounds * per_round` |

关键规则：

- `Single` 恒为一张，`quantity` / `per_round` / `rounds` 取任意值（含 0 或 `u32::MAX`）都不影响结果，
  永远校验通过。
- `Batch` 视作「一轮 `quantity` 张」，忽略 `per_round` 与 `rounds`。
- `Rounds` 忽略存储的 `quantity`，有效数量是 `per_round` 与 `rounds` 的乘积。

### 模式切换与派生

`set_mode` **只切换当前模式**，不清空、不改写三个数字：从某模式切走再切回，会保留原模式下的
用户选择。有效值在 `validate()`、`total_images()`、`summary()` 中按当前模式派生。

例如默认 `Single`（1,1,1）后依次：`set_quantity(4)`（仍是单张，`total_images` 仍为 1）→
`set_mode(Batch)`（有效 4,4,1，总计 4）→ `set_per_round(3)`、`set_rounds(2)` →
`set_mode(Rounds)`（有效 6,3,2，总计 6）→ `set_mode(Single)`（回到总计 1）。

## 边界常量

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_QUANTITY` | `16` | `Batch` 模式数量上限 |
| `MAX_PER_ROUND` | `16` | `Rounds` 模式每轮张数上限 |
| `MAX_ROUNDS` | `64` | `Rounds` 模式轮数上限 |
| `MAX_TOTAL_IMAGES` | `1024` | 任意合法选择的张数上限，即 `MAX_ROUNDS * MAX_PER_ROUND` |
| `MAX_SUMMARY_CHARS` | `48` | `summary()` 的字符上限 |

- 边界都是**闭区间**：取值等于上限视为合法（`at-bound accepted`），超过一位即拒绝。
- `total_images()` 的 `Rounds` 乘积用 `saturating_mul`，即使原始值取 `u32::MAX` 也不回绕、不 panic，
  随后按该模式上限钳制：`Batch` 钳到 `MAX_QUANTITY`，`Rounds` 钳到 `MAX_TOTAL_IMAGES`。
  因此结果既不会回绕，也不会超过这些公开常量；对通过 `validate()` 的有效值，钳制不会改变结果。
- `Batch` 上限 16 与 `MAX_PER_ROUND` 相同，因为它等同「一轮 16 张」；`Single` 恒为 1。
- `summary()` 用 `chars().take(MAX_SUMMARY_CHARS)` 按字符边界截断，绝不从多字节字符中间切。

## 接口

| 项 | 说明 |
|---|---|
| `GenerationMode` | 三种模式 `Single` / `Batch` / `Rounds`；`ALL`、`id()`、`from_id()` |
| `ControlsError` | 非法选择的拒绝原因；`code()`、英文 `Display`、`std::error::Error` |
| `GenerationControls` | 选择本体；`Default`、`mode`/`quantity`/`per_round`/`rounds` 访问器、`set_mode`/`set_quantity`/`set_per_round`/`set_rounds`、`total_images`、`validate`、`summary` |
| `ValidatedControls` | 校验后的有效值；`mode`、`quantity`、`per_round`、`rounds`、`total` |

行为要点：

- `Default`：`Single`，`quantity = per_round = rounds = 1`，是最小且恒合法的选择。
- 四个 setter 都**按给定值原样保存、不做钳制**；非法值可以存在，由 `validate()` 拒绝，
  因此不会在设置阶段 panic。
- `total_images(&self) -> u32`：按模式派生，饱和运算并按模式上限钳制。
- `validate(&self) -> Result<ValidatedControls, ControlsError>`：按模式返回有效 `quantity` /
  `per_round` / `rounds`，越界即 `Err`。`Rounds` 先校验 `rounds` 再校验 `per_round`，
  顺序与 `ai_progress::ProgressConfig::new` 一致。
- `summary(&self) -> String`：按当前存储值生成英文摘要（即使不合法也会如实显示原请求），
  例：`single: 1 image`、`batch: 4 images`、`rounds: 2 rounds of 3 images (6 total)`，按字符截断到上限。
  是否可用请以 `validate()` 为准。
- `ValidatedControls::total()`：`per_round * rounds` 饱和乘法；对校验后的值等于 `quantity()`。

## 错误码 `ControlsError`

稳定短码与英文固定说明（不回显任何输入）：

| 变体 | 适用模式 | `code()` | `Display` |
|---|---|---|---|
| `ZeroQuantity` | `Batch` | `zero_quantity` | `the quantity must be at least one` |
| `QuantityTooLarge` | `Batch` | `quantity_too_large` | `the quantity is above the limit` |
| `ZeroPerRound` | `Rounds` | `zero_per_round` | `the images per round must be at least one` |
| `PerRoundTooLarge` | `Rounds` | `per_round_too_large` | `the images per round is above the limit` |
| `ZeroRounds` | `Rounds` | `zero_rounds` | `the round count must be at least one` |
| `RoundsTooLarge` | `Rounds` | `rounds_too_large` | `the round count is above the limit` |

六个短码唯一且非空，`Display` 文本固定，可作为 `std::error::Error` 使用。

## 测试

`generation_controls::tests` 共 14 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `defaults_are_single_with_one_image` | 默认值为 `Single`、全 1、总计 1、摘要与校验 |
| `switching_modes_derives_the_active_total` | 切换模式后哪个字段驱动总计、各模式有效值与总计 |
| `single_ignores_the_stored_numbers` | `Single` 忽略 0 与 `u32::MAX`，恒为 1 |
| `batch_uses_quantity_as_one_round` | `Batch` 用 `quantity`，有效 `per_round = quantity`、`rounds = 1` |
| `rounds_use_rounds_and_per_round` | `Rounds` 用 `rounds * per_round`，忽略存储 `quantity` |
| `zero_values_are_refused_per_mode` | 0 在各模式被对应拒绝 |
| `over_limits_are_refused_per_mode` | 超上限一位与 `u32::MAX` 被对应拒绝 |
| `at_bound_values_are_accepted` | 恰好等于上限合法，`Rounds` 总计等于 `MAX_TOTAL_IMAGES` |
| `total_images_saturates_and_stays_bounded` | 极端值饱和后钳制到 `MAX_QUANTITY` / `MAX_TOTAL_IMAGES`，零值不 panic |
| `summary_is_bounded_english` | 单复数英文、常规格式、极端值截断到 `MAX_SUMMARY_CHARS` |
| `generation_mode_ids_are_unique_and_stable` | 三模式 `id()` 固定、非空、唯一，`from_id` 往返，未知返回 `None` |
| `error_codes_are_unique_and_stable` | 六个错误短码固定、非空、唯一 |
| `error_display_and_error_trait` | 六条 `Display` 文本正确，可作为 `std::error::Error` |
| `extreme_values_never_panic` | 三模式 × 多档取值（0/1/各上限/上限+1/`u32::MAX`）调用派生、校验、摘要均不 panic 且摘要不越界 |

## 接入计划（后续，不在本次范围）

本模块只交付纯逻辑，界面接入与文案留待后续 PR，保持本次「三文件、不碰面板、不加语言包」：

- 生图面板接入：在 `ai_image::ImageSession`（已有 `count`、`gen_mode`、`per_round`、`resolution`）
  之上增加一个 `GenerationControls` 字段，用它的 `mode` / `quantity` / `per_round` / `rounds`
  驱动新的模式选择控件（单选 / 批量 / 分轮）与三个数字输入；提交前调用 `validate()`，`Err` 时
  就地提示，不发起请求。
- 与进度衔接：请求通过校验后，按 `ValidatedControls::rounds()` 与 `per_round()` 构造
  `ai_progress::ProgressConfig`，再交给现有 `Progress` 跟踪；`Single` / `Batch` 都归约为
  `rounds = 1` 或 `per_round = quantity`，无需改动进度模块。
- 语言包与界面文案：模式标签、数量/每轮/轮数字段名、`summary` 展示、六个错误说明等需要新增
  约 24 个语言包键，并在 24 个语言包中同步（zh-CN / zh-TW 为中文，其余为英文源文本）；
  相关界面截图与像素级检查在接入 PR 完成，本模块不涉及。
- 界面只发命令、只读状态、不直接改文档，遵守「一切皆命令」规则。

## CI 说明

按任务约定，本机未运行 `cargo`（不编译、不测试），编译与测试交由云端 CI。建议 CI 执行：

```sh
cargo test -p tracedraw --lib generation_controls
cargo clippy --workspace --tests
```

本地已做的静态核对：

- 改动仅 3 个文件（模块、`lib.rs` 一行、本文档），`git diff --check` 通过。
- 非测试代码无 `unwrap` / `expect` / `panic!` / `todo!` / `unimplemented!`，无裸索引，无文件/网络/环境/时钟/线程访问。
- 全文（代码、注释、本文档）无 U+2014 长破折号。
- 未新增语言包键，无需运行语言包校验脚本。

## 回退

本次仅新增一个纯逻辑模块、`lib.rs` 一行注册与本文档，无数据迁移、无依赖或配置变化。
回退时删除 `apps/tracedraw/src/generation_controls.rs`、删除 `lib.rs` 中的
`mod generation_controls;` 一行并删除本文档即可；或直接 `git revert <commit>`。不影响任何既有功能与测试。
