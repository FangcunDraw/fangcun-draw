# E57 面板密度（Issue #274）

- 日期：2026-12-27
- 基线：`origin/main` `de6d676`
- 分支：`feat/e57-panel-density`
- 实现：`apps/tracedraw/src/panel_density.rs`（纯逻辑，不依赖界面、网络、时钟、线程或文件系统）
- 规格来源：Issue #274「面板密度」与任务书

## 范围与边界

面板按三档密度排版：紧凑（`compact`）、标准（`standard`）、舒适（`comfortable`）。
每档由一组基准值乘以该档的倍率，派生出固定的间距记号（行高、控件间距、内边距、
字体缩放）。调用方不需要知道具体数字，只需要取当前档位的记号表。

模块只负责档位定义、记号派生、取值校验、带版本号的严格导出与导入。
模块内部不使用 `std::fs`、`std::env`、`std::process`，不读时钟
（不使用 `SystemTime::now`、`Instant`），不联网，不起线程，
因此浏览器（wasm32）构建可以直接编译运行。

本次不做界面，因此没有截图、没有 24 种语言包键，也没有改 `ui/theme.rs`、
`settings.rs`、`docs/features.md` 或其他模块行为；该 PR 保持 Draft，只新增逻辑模块。
模块自包含，不引用其他模块的 API。

## 档位与记号表

基准值（标准档）：

| 记号 | 基准常量 | 基准值 |
|---|---|---|
| `row_height` | `BASE_ROW_HEIGHT` | `24.0` 界面点 |
| `control_spacing` | `BASE_CONTROL_SPACING` | `6.0` 界面点 |
| `padding` | `BASE_PADDING` | `8.0` 界面点 |
| `font_scale` | `BASE_FONT_SCALE` | `1.0` 倍 |

各档倍率与派生结果（记号值 = 基准值 × 倍率）：

| 档位 | `id()` | 行高倍率 | 控件间距倍率 | 内边距倍率 | 字体倍率 | `row_height` | `control_spacing` | `padding` | `font_scale` |
|---|---|---|---|---|---|---|---|---|---|
| `Density::Compact` | `compact` | `COMPACT_ROW_MULTIPLIER` 0.75 | `COMPACT_CONTROL_MULTIPLIER` 0.5 | `COMPACT_PADDING_MULTIPLIER` 0.75 | `COMPACT_FONT_MULTIPLIER` 0.9 | 18.0 | 3.0 | 6.0 | 0.9 |
| `Density::Standard` | `standard` | `STANDARD_ROW_MULTIPLIER` 1.0 | `STANDARD_CONTROL_MULTIPLIER` 1.0 | `STANDARD_PADDING_MULTIPLIER` 1.0 | `STANDARD_FONT_MULTIPLIER` 1.0 | 24.0 | 6.0 | 8.0 | 1.0 |
| `Density::Comfortable` | `comfortable` | `COMFORTABLE_ROW_MULTIPLIER` 1.25 | `COMFORTABLE_CONTROL_MULTIPLIER` 1.5 | `COMFORTABLE_PADDING_MULTIPLIER` 1.25 | `COMFORTABLE_FONT_MULTIPLIER` 1.15 | 30.0 | 9.0 | 10.0 | 1.15 |

`Density::ALL` 固定为 `[Compact, Standard, Comfortable]`（由紧到松），
`Default` 为 `Standard`。四个记号在紧凑、标准、舒适三档之间严格递增，
所有记号都是有限且大于零的数，并且全部落在下面列出的公开边界之内。

## 边界

| 常量 | 值 | 含义 |
|---|---|---|
| `MIN_ROW_HEIGHT` | `12.0` | 自定义行高下限 |
| `MAX_ROW_HEIGHT` | `48.0` | 自定义行高上限 |
| `MIN_FONT_SCALE` | `0.75` | 自定义字体缩放下限 |
| `MAX_FONT_SCALE` | `2.0` | 自定义字体缩放上限 |
| `MAX_EXPORT_BYTES` | `1024` | 导入文档的字节上限 |
| `MAX_NESTING_DEPTH` | `8` | 导入文档允许的最大嵌套层数 |

## 校验规则

- 非有限值（NaN、正无穷、负无穷）返回 `NonFiniteValue`。
- 零或负数返回 `NonPositiveValue`。
- 有限且为正、但越出上表边界的值返回 `ValueOutOfRange`。
- 被拒绝的值不写入设置：`set_row_height` / `set_font_scale` 失败时，
  已存的档位和自定义值保持原样。
- `validate()` 复核已存的自定义值；`tokens()` 把档位记号与自定义值合并，
  由于自定义值在写入时已校验，合并结果必然有限且大于零。
- 派生辅助 `apply(base)`：按当前档位的行高倍率缩放 `base`，再夹到
  `MIN_ROW_HEIGHT` 与 `MAX_ROW_HEIGHT` 之间。`base` 非有限或不大于零时拒绝；
  乘积超出 `f64` 范围时按 `MAX_ROW_HEIGHT` 处理。
  **不变量：应用记号永远不会产生非有限值或零值**，返回值恒为有限数且不小于
  `MIN_ROW_HEIGHT`。

## 持久化格式

版本 1 文档，四个字段固定、全部必填、顺序固定：

```json
{"version":1,"density":"standard","row_height":null,"font_scale":null}
```

| 字段 | 类型 | 规则 |
|---|---|---|
| `version` | 无符号整数 | 必须为 `1`；非数字返回 `WrongType`，其他数值（含小数、负数、溢出整数）返回 `UnsupportedVersion` |
| `density` | 字符串 | `compact` / `standard` / `comfortable` 之一，大小写敏感、不去空白；其他值返回 `UnknownDensity` |
| `row_height` | 数字或 `null` | `null` 表示用档位自身的行高；其他类型返回 `WrongType`；越界返回 `ValueOutOfRange` |
| `font_scale` | 数字或 `null` | `null` 表示用档位自身的字体缩放；其他类型返回 `WrongType`；越界返回 `ValueOutOfRange` |

导入是严格的，且**失败时现有设置保持原样**：导入先把文档读成一个候选设置，
全部校验通过后才整体替换。

- 字节数大于 `MAX_EXPORT_BYTES` 返回 `DocumentTooLarge`；
- 嵌套层数大于 `MAX_NESTING_DEPTH` 返回 `DocumentTooDeep`（在解析之前扫描，
  防止恶意文档把 JSON 读取器带进深层递归）；
- 不是合法 JSON 返回 `MalformedDocument`；
- 顶层不是对象返回 `NotAnObject`；
- 出现 4 个字段之外的字段返回 `UnknownField`；
- 缺字段返回 `MissingField`；
- 字段类型不符返回 `WrongType`。

导出的数字用 Rust 的最短可往返十进制写法，不使用指数形式，读回即原值；
导出文本恒小于 `MAX_EXPORT_BYTES`。

## 接口

| 项 | 说明 |
|---|---|
| `DENSITY_VERSION` | 序列化格式版本，固定为 `1` |
| `BASE_*` / `*_MULTIPLIER` | 上表中的基准值与各档倍率常量 |
| `MIN_ROW_HEIGHT` / `MAX_ROW_HEIGHT` / `MIN_FONT_SCALE` / `MAX_FONT_SCALE` / `MAX_EXPORT_BYTES` / `MAX_NESTING_DEPTH` | 公开边界 |
| `Density` | `Compact`、`Standard`、`Comfortable`；`ALL`、`id()`、`parse(&str)`、`row_multiplier()`、`control_multiplier()`、`padding_multiplier()`、`font_multiplier()`、`tokens()`、`apply(base)`、`Default` |
| `DensityTokens` | `row_height`、`control_spacing`、`padding`、`font_scale`；`is_usable()` |
| `DensityError` | 12 种拒绝原因；`ALL`、`code()`、英文 `Display`、`std::error::Error` |
| `DensitySettings` | `new()`、`with_density(Density)`、`density()`、`set_density(Density)`、`custom_row_height()`、`custom_font_scale()`、`set_row_height(f64)`、`set_font_scale(f64)`、`clear_row_height()`、`clear_font_scale()`、`tokens()`、`apply(f64)`、`validate()`、`export_json()`、`import_json(&str)`、`Default` |

```rust
use crate::panel_density::{Density, DensitySettings};

let mut settings = DensitySettings::new();
settings.set_density(Density::Compact);
let tokens = settings.tokens();
let row = settings.apply(24.0)?;

// 持久化：导出文本由宿主写入配置，导入失败时设置保持原样。
let text = settings.export_json();
let mut restored = DensitySettings::new();
restored.import_json(&text)?;
```

## 错误短码

| 错误 | `code()` | 说明 |
|---|---|---|
| `NonFiniteValue` | `non_finite_value` | 值不是有限数 |
| `NonPositiveValue` | `non_positive_value` | 值为零或负 |
| `ValueOutOfRange` | `value_out_of_range` | 值越出公开边界 |
| `MalformedDocument` | `malformed_document` | 文档不是合法 JSON |
| `DocumentTooLarge` | `document_too_large` | 文档超过 `MAX_EXPORT_BYTES` |
| `DocumentTooDeep` | `document_too_deep` | 文档嵌套超过 `MAX_NESTING_DEPTH` |
| `NotAnObject` | `not_an_object` | 顶层不是 JSON 对象 |
| `UnknownField` | `unknown_field` | 出现未知字段 |
| `MissingField` | `missing_field` | 缺少必填字段 |
| `WrongType` | `wrong_type` | 字段类型不符 |
| `UnsupportedVersion` | `unsupported_version` | 版本不是 `1` |
| `UnknownDensity` | `unknown_density` | 档位名不存在 |

12 个短码互不重复、均为非空 snake_case；`Display` 为固定英文句子，
**不回显被拒绝的输入**，因此超长或恶意文档不会进入错误信息。

## 测试

`panel_density::tests` 共 14 项，全部在内存中运行，不联网、不读时钟、不访问文件。

| 测试 | 覆盖点 |
|---|---|
| `the_default_density_is_standard` | 默认档位为标准，无自定义值，`validate()` 通过 |
| `all_lists_the_levels_in_order_and_the_ids_round_trip` | `ALL` 顺序与数量、id 为 snake_case、`id()` / `parse()` 往返 |
| `an_unknown_density_id_is_refused` | 未知、大小写不同、带空白的档位名被拒，导入失败后设置不变 |
| `every_level_has_finite_positive_tokens` | 三档四个记号均有限且大于零，且落在公开边界内 |
| `compact_is_tighter_and_comfortable_is_looser_for_every_token` | 每个记号都满足 紧凑 < 标准 < 舒适 |
| `the_proportions_match_the_documented_multipliers` | 记号与基准值之比等于文档倍率（容差 1e-9），标准档等于基准表 |
| `set_density_changes_only_the_density` | 换档只改档位，自定义行高与字体缩放保留 |
| `custom_values_outside_the_bounds_are_refused_and_never_stored` | NaN、无穷、零、负数、越界值被各自的错误拒绝且不入库；边界值被接受；被拒后已存值保留 |
| `apply_clamps_and_never_returns_a_non_finite_value` | 缩放与夹取、极小与极大 base、非法 base 被拒，返回值恒有限且在边界内 |
| `export_and_import_round_trip_keeps_the_level_and_the_overrides` | 三档与带自定义值往返一致，导出文本稳定且不超字节上限，默认文档与格式说明一致 |
| `a_strict_import_refuses_and_leaves_the_settings_untouched` | 未知字段、版本不符（含小数版本）、类型错误、缺字段、未知档位、越界、负值、非对象、非法 JSON、超长文档、过深文档逐项被拒且设置不变，随后仍能正常导入 |
| `error_codes_are_unique_and_the_messages_are_fixed_english` | 12 个短码唯一且为 snake_case，消息为非空 ASCII 且不含被拒输入，`std::error::Error` 可用 |
| `extreme_and_malformed_inputs_never_panic` | 20 种畸形文档与极端数值都不 panic；嵌套扫描只计字符串之外的括号 |
| `an_override_never_leaves_the_tokens_outside_the_bounds` | 取边界值的自定义值经导出导入后仍在边界内且 `validate()` 通过 |

## 接入方式（后续 PR）

本次不接界面。后续 PR 计划：

1. 在 `settings.rs` 增加一项设置条目，保存时用 `export_json()`，
   读取时用 `import_json()`；导入失败时保留原值并提示用户。
2. 面板绘制时改为读取 `DensitySettings::tokens()`，切换档位后立即生效
   （下一帧即重排，不等待重启）。
3. 高对比度主题与窄面板下的检查：三档都要在窄面板里不出现截断或重叠，
   高对比度下控件边框与间距仍然可辨。
4. 24 种语言包键与截图放到更后面的 PR，本次不提供。
5. 届时再更新 `docs/features.md` 的对应行。

云端可运行以下命令验证：

```sh
cargo test -p tracedraw --lib panel_density
cargo build -p tracedraw
cargo build --target wasm32-unknown-unknown --profile web -p tracedraw
```

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustc`、`rustfmt`、`clippy`），
**以云端 CI 为准**。

- 已完成：对照真实源码复核 `apps/tracedraw/src/lib.rs` 的模块声明风格与插入位置，
  以及 `serde_json` 在 `apps/tracedraw` 中的既有用法（与 `assistant/plugin_manifest.rs`
  相同的 `Value` / `Map` 严格解析方式）；逐段按编译器视角检查了所有权、借用、类型、
  结构体字面量字段完整性和测试断言；确认非测试代码没有 `unwrap`、`expect`、
  `panic!`、`todo!`、`unimplemented!` 或对外部数据的裸索引，没有 `std::fs`、时钟、
  环境、进程、线程或网络调用，没有新增依赖，没有 em dash，未改动其他模块。
- 未验证：真实编译与 `cargo test` 运行结果、`cargo clippy` 告警、`rustfmt` 格式检查、
  wasm32 构建；需要云端 CI 运行上面的命令确认。

## 可回退方法

删除 `apps/tracedraw/src/panel_density.rs`、`docs/fangcun/e57-panel-density.md`，
并移除 `apps/tracedraw/src/lib.rs` 中的 `mod panel_density;` 一行即可。
该模块自包含，没有其他模块引用，也没有界面或语言包改动，回退不影响任何现有功能。
