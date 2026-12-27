# E80 文字与背景对比度（Issue #297）

- 日期：2026-12-27
- 基线：`origin/main` `de6d676`
- 分支：`feat/e80-contrast`
- 实现：`apps/tracedraw/src/contrast.rs`（纯逻辑，不依赖界面、网络、时钟、线程或文件系统）
- 规格来源：Issue #297 与任务书
- 本次只改 3 个文件：新增 `contrast.rs`、新增本文件、在 `apps/tracedraw/src/lib.rs`
  增加一行 `mod contrast;`

## 范围与边界

计算一对 8 位 sRGB 颜色（文字色与背景色）的 WCAG 2.1 对比度，给出等级
（AAA、AA、AA 大字、不合格），并在不达标时给出「最近的可达标前景色」建议。

模块只做解析、计算、分级、建议与报错，不做任何界面，不改动任何已有颜色代码，
不改动 `crates/core/src/color.rs`。本 PR 保持 Draft：对比度徽标、「采用建议」
按钮和 24 种语言的界面文案都在后续 PR 里做。

纯逻辑约束：不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、
`Instant`、网络和线程，浏览器（wasm32）构建可直接编译；非测试代码没有
`unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也没有对外部数据的
裸索引；所有结构体字面量都写全字段；只用固定工具链 1.97.0 上已有的标准库接口。

采用建议是宿主行为：由宿主在用户确认后自己把颜色应用到文字上，作为一次编辑、
一步撤销。本模块从不修改文档。

## WCAG 2.1 公式

1. 每个通道 `c`（0 到 255）先除以 255 得到 `c / 255`。
2. 线性化：`c <= 0.03928` 时为 `c / 12.92`，否则为 `((c + 0.055) / 1.055) ^ 2.4`。
3. 相对亮度：`L = 0.2126 R + 0.7152 G + 0.0722 B`。
4. 对比度：`(Lmax + 0.05) / (Lmin + 0.05)`，两个颜色顺序无关。

结果钳制在 `[1.0, 21.0]`，并且永远不会出现 NaN（不是有限数时返回 1.0）。
黑底白字正好是 21.0，同色是 1.0。

## 等级表

| 等级 | 条件 | 短码 | 说明 |
|---|---|---|---|
| `ContrastGrade::Aaa` | `ratio >= AAA_NORMAL`（7.0） | `aaa` | 最高等级 |
| `ContrastGrade::Aa` | `ratio >= AA_NORMAL`（4.5） | `aa` | 正文达标 |
| `ContrastGrade::AaLarge` | `ratio >= AA_LARGE`（3.0） | `aa_large` | 仅大字达标 |
| `ContrastGrade::Fail` | 其余 | `fail` | 不达标 |

阈值常量 `AAA_NORMAL = 7.0`、`AA_NORMAL = 4.5`、`AA_LARGE = 3.0` 为公开常量。
`grade(ratio)` 在阈值处按 `>=` 判定，正好等于阈值算通过；NaN 判为 `fail`。

已知的公开样本（白底）：`#767676` 约 4.54（AA）、`#595959` 约 7.00（AAA）、
`#949494` 约 3.03（AA 大字）；`#595959` 在黑底上约 2.998，低于 3.0，判 `fail`。

## 建议算法与限制

`suggest_foreground(fg, bg, target)`：

1. 若当前一对已经满足 `target`，返回 `None`。
2. 把 `fg` 换成 HSL，保持色相与饱和度不变，只移动亮度：
   每次 `LIGHTNESS_STEP = 0.01`，先试变暗、再试变亮，步数从 1 递增到
   `MAX_SUGGESTION_STEPS = 48`，也就是每个方向最多走 0.48 的亮度区间。
3. 第一个达到 `target` 的候选即为结果；同一步里先取变暗的一侧，
   所以结果是变化最小的那一个，并且每次运行结果相同（确定性）。
4. 新亮度越出 0 到 1 的候选直接丢弃；颜色没有变化的候选也丢弃。
5. 走完步数仍没有候选达标时返回 `None`。

限制：

- 搜索有界（每方向 48 步），只改亮度，色相与饱和度保持不变（8 位取整会带来
  极小的偏差，测试里用容差检查）。
- 「无解」的情况确实存在：例如背景 `#757575`、前景 `#808080`、目标 AA，
  黑白两端都达标，但从该前景出发在界内走不到两端，返回 `None`。
- 建议值是 8 位取整后的颜色，`Suggestion.ratio` 与 `grade` 就是这个取整后
  颜色对背景的实际结果，不是理论值。
- 建议不修改文档，是否采用由宿主决定。

## 接口

| 项 | 说明 |
|---|---|
| `AAA_NORMAL` / `AA_NORMAL` / `AA_LARGE` | 等级阈值，公开常量 |
| `MAX_HEX_TEXT_LEN` | 颜色文本字节上限，`7`（即 `#rrggbb`） |
| `MAX_SUGGESTION_STEPS` | 建议搜索的最大步数，`48` |
| `LIGHTNESS_STEP` | 建议搜索每一步的 HSL 亮度增量，`0.01` |
| `Rgb` | `r`、`g`、`b: u8`，`Copy`、`PartialEq`、`Eq`、`Hash`；`BLACK`、`WHITE`、`new()`、`parse()`、`to_hex()` |
| `parse_hex(&str)` | 严格解析 `#rrggbb` 与 `#rgb`，大小写不敏感 |
| `relative_luminance(Rgb) -> f64` | 相对亮度 |
| `contrast_ratio(fg, bg) -> f64` | 对比度，钳制在 1.0 到 21.0 |
| `ContrastGrade` | `Aaa`、`Aa`、`AaLarge`、`Fail`；`ALL`、`code()`、`passes()` |
| `grade(ratio) -> ContrastGrade` | 分级 |
| `ContrastTarget` | `Aa`、`AaLarge`；`ALL`、`ratio()`、`code()` |
| `ContrastReport` | `ratio`、`grade`、`foreground`、`background`；`summary()` |
| `report(fg, bg) -> ContrastReport` | 一次性给出比值、等级和这一对颜色 |
| `Suggestion` | `color`、`ratio`、`grade` |
| `suggest_foreground(fg, bg, target) -> Option<Suggestion>` | 最近可达标前景色 |
| `ContrastError` | 解析失败原因；`ALL`、`code()`、`Display`、`std::error::Error` |

```rust
use crate::contrast::{
    contrast_ratio, grade, parse_hex, report, suggest_foreground, ContrastGrade,
    ContrastTarget, Rgb,
};

let foreground = parse_hex("#999999")?;
let background = Rgb::WHITE;

let study = report(foreground, background);
let line = study.summary(); // 例如 "#999999 on #ffffff: contrast 2.85 (fail)"

// 采用建议由宿主完成：应用一次编辑，可撤销一步。
if let Some(suggestion) = suggest_foreground(foreground, background, ContrastTarget::Aa) {
    let _ = (suggestion.color, suggestion.ratio, suggestion.grade);
}
```

`summary()` 是稳定的单行英文文本，只包含两个十六进制颜色、两位小数的比值和
等级短码，长度有界，不回显任何外部输入。

## 错误码

`ContrastError` 的稳定 snake_case 短码（`code()`）与英文 `Display`：

| 变体 | 短码 | 含义 |
|---|---|---|
| `Empty` | `empty_text` | 文本为空 |
| `MissingHash` | `missing_hash` | 缺少开头的 `#` |
| `TooLong` | `text_too_long` | 超过 `MAX_HEX_TEXT_LEN` 字节 |
| `ForbiddenCharacter` | `forbidden_character` | 含空格、其他空白字符或控制字符 |
| `NotHex` | `not_hexadecimal` | 含非十六进制字符 |
| `WrongLength` | `wrong_length` | 数字个数既不是 3 也不是 6 |

错误信息不携带被拒绝的原字符串，也不含任何颜色值。

## 测试

`contrast::tests` 共 15 项，全部在模块内完成，不联网、不读时钟、不访问文件。

| 测试 | 覆盖点 |
|---|---|
| `black_on_white_is_the_full_contrast` | 黑白正好 21.0（位级相等），顺序无关，黑亮度为 0、白亮度约 1 |
| `one_colour_on_itself_has_no_contrast` | 同色正好 1.0 且判 `fail` |
| `known_pairs_match_the_published_ratios` | 白底 `#767676` 约 4.54（AA）、`#595959` 约 7.00（AAA）、`#949494` 约 3.03（AA 大字），`#595959` 黑底低于 3.0（`fail`） |
| `the_grade_passes_exactly_at_the_thresholds` | 7.0、4.5、3.0 边界通过，略低于阈值降级，NaN 为 `fail`，短码稳定 |
| `the_shorthand_is_the_long_form_in_any_case` | `#rgb` 与 `#rrggbb` 等价，大小写不敏感 |
| `bad_colour_text_is_refused_with_its_own_error` | 空串、缺 `#`、长度不对、非十六进制、非 ASCII、控制字符、空白、超长各自报错 |
| `a_colour_goes_to_hex_and_back` | `to_hex()` 输出与解析往返 |
| `the_report_holds_the_pair_and_summarises_in_one_line` | 报告字段正确，`summary()` 单行、含两个十六进制颜色与等级短码、长度有界、稳定 |
| `a_suggestion_reaches_the_target_and_agrees_with_its_grade` | 建议达标、自身 `grade` 与比值一致、比值与实际重算一致 |
| `the_suggestion_is_the_smallest_step_that_passes` | 往回退一步的候选仍不达标，且移动不超过搜索界 |
| `the_suggestion_keeps_the_hue` | 通道顺序与主通道不变，色相与饱和度变化在容差内（白底与黑底各一例） |
| `a_pair_that_already_passes_gets_no_suggestion` | 已达标返回 `None`；只达大字等级的一对在 AA 下有建议、在 AA 大字下无建议 |
| `a_target_no_colour_in_the_bound_reaches_gives_nothing` | 界内两个方向的极端候选都不达标时返回 `None`，不 panic |
| `the_error_codes_are_unique_and_the_messages_are_english` | 6 个短码唯一且只含小写字母与下划线，`Display` 非空、纯 ASCII、不含颜色值，`std::error::Error` 可用 |
| `extreme_input_never_panics` | 8 组极端颜色两两组合：比值在 1.0 到 21.0、不是 NaN、建议自洽；各种畸形文本与 4096 字节长文本都被拒绝 |

## 接入方式

`apps/tracedraw/src/lib.rs` 在 `mod connectors;` 之后、`mod content_link;` 之前
增加一行（保持原有排序风格）：

```rust
mod contrast;
```

后续 PR（不在本次范围）：

1. 在颜色面板或文字属性里显示对比度徽标，文字取自等级与比值。
2. 「采用建议」按钮：宿主把 `Suggestion.color` 作为一次编辑应用，带一步撤销。
3. 24 种语言的界面文案键，写进 i18n 表，不在界面里直接写字符串。
4. 需要时把 `ContrastReport` 的 `summary()` 用于日志。

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustc`、`rustfmt`、`clippy`），CI 为准：

- 已完成：对照真实源码复核 `apps/tracedraw/src/lib.rs` 的模块声明位置与风格、
  `crates/core/src/color.rs`（未改动，只用于确认不重复既有类型）；
  逐段按编译器视角检查了所有权、借用、类型、模式匹配与全部结构体字面量的字段
  完整性；所有数值期望（4.54、7.00、3.03、建议步数、无解样本、边界候选）
  用独立的浮点脚本按同一公式与同一算法复算过；
  确认非测试代码没有 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`、
  外部数据裸索引、`std::fs`、时钟、线程或网络调用，没有新增依赖，没有 em dash，
  整个文件为纯 ASCII。
- 未验证：真实编译、`cargo test -p tracedraw --lib contrast` 的运行结果、
  `cargo clippy --workspace --tests` 告警、`rustfmt` 格式检查、wasm32 构建；
  需要云端 CI 运行下面的命令确认。

```sh
cargo test -p tracedraw --lib contrast
cargo clippy --workspace --tests
cargo build -p tracedraw
```

## 可回退方法

删除 `apps/tracedraw/src/contrast.rs` 与 `docs/fangcun/e80-contrast.md`，并移除
`apps/tracedraw/src/lib.rs` 中的 `mod contrast;` 一行即可。该模块自包含，没有
其他模块引用，也没有界面、语言包或已有颜色代码的改动，回退不影响任何现有功能。
