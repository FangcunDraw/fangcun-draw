# E07 AI 生图参数选择（#177、#414）

## 创建图像面板

在「创建图像」的「生图方式」区域选择「并发」或「顺序」，再选择图像数。
默认并发，总数可选 1 到 4 张。「顺序」额外显示「每轮张数」，也可选 1 到 4。
切回并发会隐藏每轮设置，保留原选择供下次切换使用。摘要显示总张数、轮数与预计生成请求数。
用户点击生成后才开始本次任务。

| 面板选择 | 底层模式 | 实际发送 |
|---|---|---|
| 总数为 1 | `Single` | 一轮一张 |
| 并发且总数大于 1 | `Batch` | 同一轮提交全部图片 |
| 顺序且总数大于 1 | `Rounds` | 每轮最多提交选定张数，最后一轮只提交剩余数量 |

例如选择 3 张、顺序、每轮 2 张，第一轮生成 2 张，第二轮只生成 1 张。
使用无参考图的 OpenAI 图像接口时预计发送 2 次生成请求。带参考图或使用其他逐张生成的服务时预计 3 次。
离线模拟不发送请求。摘要只估算生成请求，后续图片下载与原有 HTTP 自动重试另计，不能用此数字推算最终扣费。

## 提交、进度和停止条件

- `apps/tracedraw/src/ui/ai_generate_docker.rs` 的 `generation_row` 调用
  `ui/ai_generation_controls.rs`。界面使用 `ImageSession` 的 `count`、`gen_mode` 和
  `per_round`。尺寸、比例及插入到绘图选项沿用原有控件。
- `ai_image/rounds.rs` 的 `Plan` 根据当前选择构造并校验 `GenerationControls`。
  顺序模式的每轮张数最多等于总张数，轮数按总数除以每轮张数向上取整。面板始终以用户选定的总张数为上限。
- 当前轮的生成请求、重试和链接图片下载结束并收齐预计图片后，才排队发送下一轮。
  运行中不能重复启动。取消、切换文档或页面、切换模拟状态，以及多轮任务的服务配置或密钥发生变化时，停止后续轮次。
  已经发到服务端的请求可能仍在运行。
- 只有 HTTP 2xx 响应中的图片链接可触发下载，其他状态码沿用服务错误处理。
  面板还会按单次请求和当前轮次限制接收的图片数量。多返回的图片不会进入候选列表或插入画布，后续轮次也会停止。
- `ai_image/generation.rs` 和 `ui/ai_generation_progress.rs` 按实际目标张数显示进度。
  整轮能填满时使用轮数与每轮张数建立 `ProgressConfig`。末轮不足时按总张数建立进度，
  另由 `Order` 记录当前轮次，避免把 3 张显示为 4 张。
- 界面区分准备、生成、接收图片及最终结果。部分失败、超时或缺图会保留已完成的图片，
  不再提交下一轮。取消会停止等待，界面显示取消状态。
- 这一分轮入口只用于「创建图像」。脚本、矢量、重绘图像与文字绘图保持各自原有流程。

## 参数模型

`apps/tracedraw/src/generation_controls.rs` 校验每次选择的参数，运行过程由 `ai_progress` 和
`ai_image/rounds.rs` 跟踪。下表和常量描述通用模型的完整轮次容量。
面板另外执行 1 到 4 张的限制，并按余量缩短最后一轮。

### 通用模型的模式与推导表

`GenerationControls` 有四个字段：`mode`、`quantity`、`per_round`、`rounds`。不同模式按需读取字段，`validate()` 按模式返回有效值。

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

### 通用模型上限

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_QUANTITY` | `16` | `Batch` 模式数量上限 |
| `MAX_PER_ROUND` | `16` | `Rounds` 模式每轮张数上限 |
| `MAX_ROUNDS` | `64` | `Rounds` 模式轮数上限 |
| `MAX_TOTAL_IMAGES` | `1024` | 任意合法选择的张数上限，即 `MAX_ROUNDS * MAX_PER_ROUND` |
| `MAX_SUMMARY_CHARS` | `48` | `summary()` 的字符上限 |

- 边界都是闭区间：取值等于上限视为合法（`at-bound accepted`），超过一位即拒绝。
- `total_images()` 的 `Rounds` 乘积用 `saturating_mul`，即使原始值取 `u32::MAX` 也不回绕、不 panic，
  随后按该模式上限钳制：`Batch` 钳到 `MAX_QUANTITY`，`Rounds` 钳到 `MAX_TOTAL_IMAGES`。
  因此结果既不会回绕，也不会超过这些公开常量；对通过 `validate()` 的有效值，钳制不会改变结果。
- `Batch` 上限 16 与 `MAX_PER_ROUND` 相同，因为它等同「一轮 16 张」；`Single` 恒为 1。
- `summary()` 用 `chars().take(MAX_SUMMARY_CHARS)` 按字符边界截断，绝不从多字节字符中间切。

### 模型接口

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

### 模型错误码 `ControlsError`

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

## 模型测试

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

## 面板与请求测试

- `ai_image::rounds::tests` 使用模拟响应检查轮次、末轮余量、重复启动、请求预算、超时与缺图、
  等待下载或重试、取消和切换目标，以及脚本原有单批行为。
- `ui_pr414_shots` 通过离线样例点击顺序、总数 3 和每轮 2，检查窄栏布局、两轮间的等待状态与最终张数。
  设置 `FANGCUN_SHOTS` 后可输出 `414-100.png` 和 `414-150.png`。

离线样例和软件渲染用于核对界面与调度逻辑。真实服务的并发限制、计费、网络延迟及服务端取消行为需单独验证。
