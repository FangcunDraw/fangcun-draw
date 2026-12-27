# E51 面板设计令牌（Issue #268）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e51-design-tokens`
- 实现：`apps/tracedraw/src/design_tokens.rs`（纯逻辑，不依赖界面、语言包、文件系统、环境变量、进程、时钟、线程或网络，wasm32 安全）
- 规格来源：Issue #268「面板设计令牌」与任务书

## 范围与边界

本模块为面板提供一套统一、有界的设计令牌：间距、圆角、边框、字号与颜色角色。
它只做纯逻辑，不绘制任何界面，也不触碰 `ui/theme.rs`：

- 令牌的规范值保存在有界表里，每个值都是有限、为正且落在公开的最小/最大值区间内。
- 只能通过有界覆盖（`set_*`）或严格导入修改取值，越界或非有限的值会被拒绝而不是存入。
- 支持按角色查找取值，支持把整套令牌导出为带版本号的文本，并以严格规则重新导入。
- 不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、网络或线程。
- 非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不对数据做裸索引。
- 代码与注释为英文，全文没有 em dash（长破折号）。模块顶部有 `#![allow(dead_code)]`。
- 只使用 std 1.97.0 已稳定的能力（数组按值迭代、`str::split_once`、`f32` 的 `is_finite` 等），edition 2021。

本 PR 只有三个改动：新增本模块、在 `lib.rs` 加一行按字母序排列的 `mod design_tokens;`、以及这份中文文档。
界面接入、24 个语言包键与截图留到后续 PR。

## 角色枚举

五个角色枚举，每个变体都带一个稳定的 snake_case `id()`，并有 `ALL` 常量列出全部变体；
每个枚举都提供 `from_id(&str) -> Option<Self>`，保证 id 与变体可以往返。

| 枚举 | 变体（顺序） | `id()` |
|---|---|---|
| `SpacingRole` | `Xs`、`Sm`、`Md`、`Lg`、`Xl` | `xs`、`sm`、`md`、`lg`、`xl` |
| `RadiusRole` | `Sm`、`Md`、`Lg`、`Pill` | `sm`、`md`、`lg`、`pill` |
| `BorderRole` | `Hairline`、`Thin`、`Medium`、`Thick` | `hairline`、`thin`、`medium`、`thick` |
| `FontRole` | `Caption`、`Body`、`Title`、`Heading` | `caption`、`body`、`title`、`heading` |
| `ColourRole` | `Text`、`Panel`、`Surface`、`Border`、`Accent`、`Danger`、`Muted` | `text`、`panel`、`surface`、`border`、`accent`、`danger`、`muted` |

五个 `ALL` 的长度之和为 24（5 + 4 + 4 + 4 + 7），这是导入完整性检查所用的角色总数。

## 规范值表

`DesignTokens::canonical()`（与 `new()`、`Default` 等价）给出如下规范值。间距、圆角、边框、字号为 `f32`，
颜色为 `u32` 的 `0xRRGGBB`（高位字节恒为 0，不保存 alpha）。

| 类别 | 角色 | 规范值 |
|---|---|---|
| 间距 `spacing` | `Xs`、`Sm`、`Md`、`Lg`、`Xl` | 4、8、12、20、32 |
| 圆角 `radius` | `Sm`、`Md`、`Lg`、`Pill` | 3、6、12、32 |
| 边框 `border` | `Hairline`、`Thin`、`Medium`、`Thick` | 0.5、1、1.5、2 |
| 字号 `font` | `Caption`、`Body`、`Title`、`Heading` | 10、12、16、22 |
| 颜色 `colour` | `Text`、`Panel`、`Surface`、`Border`、`Accent`、`Danger`、`Muted` | `0x1A1A1A`、`0xF5F5F5`、`0xFFFFFF`、`0xD0D0D0`、`0x2F6FEB`、`0xC0392B`、`0x808080` |

四张数值表都按变体顺序严格单调递增（间距 4 < 8 < 12 < 20 < 32，字号 10 < 12 < 16 < 22，边框与圆角同理）。
所有规范值都在下面的取值边界之内并且为正。

## 取值边界

每个类别都暴露公开的最小/最大常量；越界（含负数）或非有限的值被拒绝。

| 常量 | 值 | 说明 |
|---|---|---|
| `SPACING_MIN` / `SPACING_MAX` | `1.0` / `96.0` | 间距边界（界面点），下限大于 0 |
| `RADIUS_MIN` / `RADIUS_MAX` | `1.0` / `64.0` | 圆角边界（界面点） |
| `BORDER_MIN` / `BORDER_MAX` | `0.5` / `8.0` | 边框宽度边界（界面点） |
| `FONT_MIN` / `FONT_MAX` | `6.0` / `72.0` | 字号边界（磅） |
| `COLOUR_MIN` / `COLOUR_MAX` | `0x000000` / `0xFFFFFF` | 颜色边界，`u32` 的 `0xRRGGBB` |
| `MAX_EXPORT_BYTES` | `4096` | 导出文本上限，同时是导入接受的最长字节数 |

## 文本格式（版本 1）

导出文本是行式格式，第一行为版本头，其后每行一个令牌，形如 `<group> <role>=<value>`。
组名固定为 `spacing`、`radius`、`border`、`font`、`colour`；数值用最短十进制表示，颜色用 `0x` 加六位大写十六进制。
由于规范值与覆盖值都有界，导出文本天然不超过 `MAX_EXPORT_BYTES`。

```text
tdraw-design-tokens 1
spacing xs=4
spacing sm=8
spacing md=12
spacing lg=20
spacing xl=32
radius sm=3
radius md=6
radius lg=12
radius pill=32
border hairline=0.5
border thin=1
border medium=1.5
border thick=2
font caption=10
font body=12
font title=16
font heading=22
colour text=0x1A1A1A
colour panel=0xF5F5F5
colour surface=0xFFFFFF
colour border=0xD0D0D0
colour accent=0x2F6FEB
colour danger=0xC0392B
colour muted=0x808080
```

## 严格导入规则

`import_text(&str)` 先按换行切分、跳过空行，再逐行解析。以下情况全部拒绝，且失败时保持当前令牌原样（不会残留半更新）：

| 情况 | 错误 |
|---|---|
| 文本超过 `MAX_EXPORT_BYTES` | `TooLarge` |
| 首行不是 `tdraw-design-tokens` 头 | `MissingHeader` |
| 版本字不是 `1` | `UnsupportedVersion` |
| 组名未知 | `UnknownGroup` |
| 角色 id 未知 | `UnknownRole` |
| 行结构错误或数值/颜色类型错误（含缺 `0x`、非十进制、非十六进制） | `WrongType` |
| 数值不是有限值（`NaN`、`inf`） | `NonFinite` |
| 数值或颜色超出边界 | `OutOfRange` |
| 同一角色出现多次 | `DuplicateRole` |
| 角色数量不足 24 | `MissingRole` |

导入先在一份 `canonical()` 副本上逐项应用覆盖，只有在全部 24 个角色都出现且都合法时才整体替换当前令牌；
任何一步失败都直接返回错误，当前令牌不受影响。

## 接口

| 项 | 说明 |
|---|---|
| `DesignTokens` | 令牌本体，五个有界表；`Copy`、`Clone`、`Debug`、`PartialEq` |
| `canonical()` / `new()` / `Default` | 三者为同一套规范值 |
| `spacing` / `radius` / `border` / `font_size` / `colour` | 按角色查找取值（`f32` 或 `u32`） |
| `set_spacing` / `set_radius` / `set_border` / `set_font_size` / `set_colour` | 有界覆盖，越界或非有限返回 `Err(TokenError)`，失败不改动 |
| `validate()` | 重新检查全部取值，返回第一个问题（`NonFinite` 或 `OutOfRange`），否则 `Ok(())` |
| `export_text()` | 导出为版本 1 文本（`String`） |
| `import_text(&str)` | 严格导入，成功返回 `Ok(())`，失败返回 `Err(TokenError)` 且不改变状态 |
| `SpacingRole` / `RadiusRole` / `BorderRole` / `FontRole` / `ColourRole` | 角色枚举；`ALL`、`id()`、`from_id()` |
| `TokenError` | 类型化错误；`code()`、英文 `Display`、`std::error::Error` |

```rust
use crate::design_tokens::{ColourRole, DesignTokens, SpacingRole, TokenError};

let mut tokens = DesignTokens::canonical();
assert_eq!(tokens.spacing(SpacingRole::Md), 12.0);

// 有界覆盖：范围内的值被接受，越界的值被拒绝且不改动。
assert_eq!(tokens.set_spacing(SpacingRole::Md, 14.0), Ok(()));
assert_eq!(tokens.set_spacing(SpacingRole::Md, 0.0), Err(TokenError::OutOfRange));
assert_eq!(tokens.spacing(SpacingRole::Md), 14.0);

// 往返：导出成文本，再导入另一份令牌后完全相等。
let text = tokens.export_text();
let mut restored = DesignTokens::default();
assert_eq!(restored.import_text(&text), Ok(()));
assert_eq!(restored, tokens);

// 颜色只接受 0xRRGGBB，超出 0xFFFFFF 被拒绝。
assert_eq!(tokens.set_colour(ColourRole::Accent, 0x1FFFFFF), Err(TokenError::OutOfRange));
```

## 错误码

`TokenError` 的稳定短码与英文 `Display` 文本（固定文本，不回显任何输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `MissingHeader` | `missing_header` | the text does not start with a design token header |
| `UnsupportedVersion` | `unsupported_version` | the design token version is not supported |
| `UnknownGroup` | `unknown_group` | the token group is not known |
| `UnknownRole` | `unknown_role` | the token role is not known |
| `WrongType` | `wrong_type` | the token value has the wrong type |
| `NonFinite` | `non_finite` | the token value is not a finite number |
| `OutOfRange` | `out_of_range` | the token value is outside its allowed range |
| `DuplicateRole` | `duplicate_role` | a token role appears more than once |
| `MissingRole` | `missing_role` | a token role is missing |
| `TooLarge` | `too_large` | the text is larger than the allowed limit |

十个短码全部唯一、稳定、全小写蛇形；`Display` 为固定英文句子，`Debug` 为变体名。

## 测试

`design_tokens::tests` 共 18 项，全部为纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `role_ids_round_trip` | 五个角色的 `id()` 与 `from_id()` 往返；合计 24 个角色 |
| `canonical_values_within_bounds` | 规范值全部落在公开边界内；`validate()` 通过 |
| `scales_are_monotonic` | 间距与字号严格单调递增 |
| `colours_stay_within_rgb` | 所有颜色 `<= 0xFFFFFF` |
| `validate_rejects_bad_numbers` | `NaN`、`inf`、负数、超出字号/颜色边界分别被拒 |
| `export_import_round_trip` | 覆盖若干值后导出，再导入另一份令牌完全相等；文本不超上限 |
| `import_rejects_unknown_group` | 未知组名被拒 |
| `import_rejects_unknown_role` | 未知角色被拒 |
| `import_rejects_wrong_type` | 数值非数字、颜色缺 `0x` 前缀被拒 |
| `import_rejects_bad_version_and_header` | 版本不是 1、首行非头部分别被拒 |
| `import_rejects_out_of_range` | 间距超上限、颜色超 `0xFFFFFF` 被拒 |
| `import_rejects_duplicate_and_missing_roles` | 重复角色、缺少角色被拒 |
| `import_rejects_oversized_text` | 超过 `MAX_EXPORT_BYTES` 被拒 |
| `failed_import_leaves_state` | 导入失败时令牌保持原样 |
| `overrides_are_bounded_and_lookup_works` | 有界覆盖生效、越界与 `NaN` 被拒且不改动、颜色查找 |
| `error_codes_are_unique` | 十个短码唯一且非空 |
| `error_display_and_std_error` | `Display` 非空，可作为 `std::error::Error` |
| `extreme_inputs_never_panic` | 空文本、仅头部、超长文本、缺值、未知大写角色等极端输入都不 panic |

## 接入计划

- 本 PR 只落地纯逻辑内核，不改 `ui/theme.rs`，不新增界面和语言包键。
- 后续 PR 在 `apps/tracedraw/src/ui/` 的面板绘制处读取 `DesignTokens` 的取值，把间距、圆角、边框、字号与颜色角色映射到 egui 的样式，并让面板密度、配色随令牌变化。
- 用户自定义令牌的保存与恢复走既有的设置存储，用 `export_text` / `import_text` 作为带版本号的落盘格式；导入失败时沿用上一份有效令牌。
- 需要时再补 24 个语言包键与视觉截图，本模块不引入任何用户可见字符串。

## CI 说明

- `cargo test -p tracedraw --lib design_tokens` 覆盖全部 18 项测试。
- 按 `.github/workflows/build.yml`，clippy 门禁为 `cargo clippy --workspace --exclude tracedraw -- -D warnings`，本模块所在的 `tracedraw` 应用 crate 不在该门禁内；但模块仍只用 std、无 `unsafe`、无 `unwrap` 等，保持 `cargo build -p tracedraw` 无警告。
- 模块不引入任何新依赖，`Cargo.toml` 无需改动。

```sh
cargo test -p tracedraw --lib design_tokens
cargo build -p tracedraw
```

## 回退

撤销本 PR 的合并提交即可。没有新增持久化字段，不需要迁移配置，也不影响 `ui/theme.rs` 或其他模块。
