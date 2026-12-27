# E72 密钥输入框（Issue #289）

- 日期：2026-12-27
- 基线：`origin/main` `de6d676`
- 分支：`feat/e72-secret-field`
- 实现：`apps/tracedraw/src/assistant/secret_field.rs`（纯逻辑，不依赖界面、网络、时钟、线程、进程或文件系统）
- 规格来源：Issue #289「密钥输入框」与任务书

## 范围与边界

连接管理器里的密钥输入框，本 PR 只做它的状态与规则，不画任何界面：
显示/隐藏切换、清空、粘贴校验、一个很弱的「这看起来像不像密钥」提示、
「仅存本机」说明和无障碍标签。

- 值用 `assistant::provider::Secret` 保存，其 `Debug` 与 `Display` 只打印
  `***`；只有 `revealed()` 在可见时返回明文。
- 模块不做界面，不加图标按钮，不接面板，不加 24 语言包键（留给后续 PR），
  因此没有截图，也没有改 `docs/features.md` 或其他模块行为。
- 不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、
  `Instant`、网络与线程，wasm32 可编译。
- 非测试代码没有 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，
  也没有对用户输入的裸索引；代码与注释为英文，全文没有 em dash。
- 边界常量：`MAX_SECRET_LEN` 直接 `pub use` 复用
  `provider_profiles::MAX_SECRET_LEN`（4096 字节），不重复定义；
  连续字母数字阈值复用公开常量 `provider_profiles::SECRET_RUN_LEN`（20），
  不调用该模块的私有函数。

## 状态机

字段只有两个状态：隐藏（默认）与显示。值的三种操作都不改变可见性。

| 当前状态 | 操作 | 结果状态 | 值 | 备注 |
|---|---|---|---|---|
| 隐藏 | `toggle_visible()` | 显示 | 不变 | |
| 显示 | `toggle_visible()` | 隐藏 | 不变 | |
| 任意 | `set_visible(true)` | 显示 | 不变 | |
| 任意 | `set_visible(false)` | 隐藏 | 不变 | |
| 任意 | `set_value(text)` 成功 | 不变 | 替换为去空白后的新值 | 重复设置同一个值允许 |
| 任意 | `set_value(text)` 失败 | 不变 | 保持原值 | 返回 `SecretFieldError` |
| 任意 | `paste(text)` | 不变 | 与 `set_value` 完全相同的校验 | 粘贴不特殊放行 |
| 任意 | `clear()` | 不变 | 清空 | 可见性保持原样 |

默认新建即为隐藏且为空；`Default` 与 `new()` 等价。

## 校验规则

按顺序执行，先检查原始文本，再去空白：

1. 原始文本含 `\n` 或 `\r`（即使只在末尾）：拒绝，`contains_newline`。
2. 原始文本含任何控制字符（`char::is_control`）：拒绝，`contains_control_char`。
3. 去掉首尾空白后为空（空串、纯空格、纯全角空格）：拒绝，`empty_value`。
   要清空请调用 `clear()`。
4. 去空白后的字节长度大于 `MAX_SECRET_LEN`：拒绝，`too_long`。

被拒绝时不改动已保存的值，不截断，不回显输入。错误对象只带固定英文句子。

## 掩码规则

`masked_text()` 永远返回 `MASK_CHARS = 12` 个圆点（`U+2022`），与值是否存在、
长度多少无关，因此掩码本身不泄露真实长度，也不泄露是否有值。
是否存在值请用 `has_value()`；`Display` 也只打印同一个掩码。
`Debug` 只输出 `visible`、`has_value` 和掩码，不输出值，也不输出长度。

## 密钥形状提示

`shape_hint() -> KeyShape` 是很弱、很保守的提示，只说明文本的形状，
不说明密钥是否可用，也从不返回或记录值的任何部分。

| 形状 | `code()` | 判定 |
|---|---|---|
| `Empty` | `empty` | 没有保存任何值 |
| `LooksLikeKey` | `looks_like_key` | 以已知前缀开头（不区分大小写的 `sk-`、`bearer`、`key-`），或含连续 `SECRET_RUN_LEN`（20）个及以上 ASCII 字母数字 |
| `TooShort` | `too_short` | 没有前缀、没有长串，且字符数小于 `MIN_KEY_LEN`（12） |
| `Unknown` | `unknown` | 其余情况 |

判定顺序是：空 -> 前缀或长串 -> 太短 -> 未知。长度按字符数计。

## 仅存本机说明与无障碍标签

- `local_only_notice()`：固定英文句子，说明密钥只存在本机、本模块不会把它发往任何地方。
- `a11y_label()`：固定为 `API key`。
- `a11y_toggle_label()`：隐藏时为 `Show the API key`，显示时为 `Hide the API key`。
- `accessibility_hint()`：按状态给出固定句子（未输入 / 已显示 / 已隐藏）。
- 以上四者都返回 `&'static str`，非空，且永不包含值。

## 接口

| 项 | 说明 |
|---|---|
| `MAX_SECRET_LEN` | 允许的最长值（字节），复用 `provider_profiles::MAX_SECRET_LEN` |
| `MASK_CHARS` | 掩码圆点个数，固定 `12` |
| `MIN_KEY_LEN` | 非 `TooShort` 所需的最短字符数，`12` |
| `SecretField` | 字段本体：`secret: Secret` + `visible: bool`（默认隐藏），`Clone`、`Default`、自定义 `Debug` 与 `Display` |
| `SecretField::new()` | 空且隐藏的字段 |
| `set_value(&str) -> Result<(), SecretFieldError>` | 校验并替换值，不改可见性 |
| `paste(&str) -> Result<(), SecretFieldError>` | 与 `set_value` 相同校验 |
| `clear()` | 清空值，不改可见性 |
| `toggle_visible()` / `set_visible(bool)` / `is_visible()` | 显示/隐藏状态机 |
| `has_value()` / `len()` / `is_empty()` | 是否有值、值的字节长度、是否为空 |
| `revealed() -> Option<&str>` | 仅在可见且有值时返回明文，否则 `None` |
| `masked_text() -> String` | 定长掩码 |
| `shape_hint() -> KeyShape` | 弱形状提示 |
| `local_only_notice()` / `a11y_label()` / `a11y_toggle_label()` / `accessibility_hint()` | 固定英文文本 |
| `KeyShape` | `Empty`、`TooShort`、`LooksLikeKey`、`Unknown`；`code()` |
| `SecretFieldError` | `EmptyValue`、`ContainsNewline`、`ContainsControlChar`、`TooLong`；`code()`、英文 `Display`、`std::error::Error` |

```rust
use crate::assistant::secret_field::{KeyShape, SecretField, SecretFieldError};

let mut field = SecretField::new();
field.set_value("sk-test-0000000000000000")?;
assert!(!field.is_visible());
assert_eq!(field.revealed(), None);
assert_eq!(field.masked_text().chars().count(), 12);
assert_eq!(field.shape_hint(), KeyShape::LooksLikeKey);

field.toggle_visible();
assert_eq!(field.revealed(), Some("sk-test-0000000000000000"));

// 粘贴与输入走同一套校验，换行被拒绝，原值保留。
assert_eq!(
    field.paste("sk-test-0000000000000000\n"),
    Err(SecretFieldError::ContainsNewline)
);
field.clear();
```

## 错误码

| 变体 | `code()` | 含义 |
|---|---|---|
| `EmptyValue` | `empty_value` | 去掉空白后为空 |
| `ContainsNewline` | `contains_newline` | 含换行 |
| `ContainsControlChar` | `contains_control_char` | 含控制字符 |
| `TooLong` | `too_long` | 超过 `MAX_SECRET_LEN` |

四个短码唯一、稳定、全小写蛇形；`Display` 为固定英文句子，`Debug` 为变体名，
两者都不含值或值的任何部分。

## 测试

`assistant::secret_field::tests` 共 16 项，全部使用假密钥
（`sk-test-0000000000000000` 等），不联网、不读时钟、不访问文件。

| 测试 | 覆盖点 |
|---|---|
| `a_new_field_is_empty_and_hidden` | 默认隐藏且为空，`revealed()` 为 `None`，形状为 `empty` |
| `visibility_toggles_both_ways` | `toggle_visible` 双向、`set_visible`、`is_visible` |
| `the_value_is_revealed_only_while_visible` | 仅可见且有值时返回明文 |
| `the_mask_has_a_constant_length_whatever_the_value` | 空、短值、最长值的掩码长度都是 `MASK_CHARS` |
| `clear_empties_the_field_and_keeps_visibility` | 清空后为空且可见性不变 |
| `setting_the_same_value_again_keeps_visibility` | 重复设置同一个值允许且不改可见性 |
| `control_characters_and_line_breaks_are_refused` | 换行与控制字符被拒绝，原值保留 |
| `empty_whitespace_only_and_oversized_values_are_refused` | 空、纯空白、超长被拒绝，边界长度通过 |
| `surrounding_whitespace_is_trimmed` | 首尾空格与全角空格被去掉 |
| `the_shape_hint_is_weak_and_never_echoes_the_value` | 空 / 太短 / 前缀 / 长串 / 未知 |
| `debug_output_never_contains_the_value` | `Debug` 与 `Display` 不含假密钥的任何部分，也不含长度 |
| `error_messages_never_contain_the_value` | 错误文本与调试输出不含值 |
| `error_codes_are_unique_and_stable` | 四个短码唯一、稳定，`std::error::Error` 可用 |
| `the_notice_and_the_labels_are_fixed_and_value_free` | 仅存本机说明与三个标签非空且不含值 |
| `the_stored_secret_stays_masked` | 复用 `Secret`：`Debug` 为 `Secret(***)`、`Display` 为 `***` |
| `extreme_inputs_do_not_panic` | 超长输入被拒绝、Unicode 被接受且按字节计长 |

## 接入方式

`apps/tracedraw/src/assistant/mod.rs` 只加一行：

```rust
pub mod secret_field;
```

后续 PR 再做：输入框旁的眼睛/清除图标按钮、把 `SecretField` 接到连接管理器
面板、`local_only_notice` 与无障碍标签的 24 语言包键，以及窄面板截图。
本 PR 保持 Draft，不改界面。

云端可运行以下命令验证：

```sh
cargo test -p tracedraw --lib assistant::secret_field
cargo clippy --workspace --tests
cargo build -p tracedraw
cargo build --target wasm32-unknown-unknown --profile web -p tracedraw
```

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustfmt`、`clippy`、`rustc`），CI 才是权威：

- 已完成：逐项对照真实源码核对了 `provider::Secret` 的
  `new(impl Into<String>)`、`expose() -> &str`、`is_empty()` 与掩码式
  `Debug`/`Display`，以及 `provider_profiles` 中公开的 `MAX_SECRET_LEN`
  与 `SECRET_RUN_LEN`；确认没有调用该模块的私有函数；按编译器视角检查了
  结构体字面量字段齐全、无遮蔽辅助函数名的局部变量、无悬垂临时值；
  确认非测试代码没有 `unwrap`、`expect`、`panic!`、`todo!`、
  `unimplemented!` 和裸索引，没有文件、时钟、环境、进程、网络、线程调用，
  没有新增依赖，没有 em dash，未改动其他模块。
- 未验证：真实编译与 `cargo test` 运行结果、clippy 告警、`rustfmt` 格式检查、
  wasm32 构建；需要云端 CI 运行上面的命令确认。

## 可回退方法

删除 `apps/tracedraw/src/assistant/secret_field.rs`、
`docs/fangcun/e72-secret-field.md`，并移除
`apps/tracedraw/src/assistant/mod.rs` 中的 `pub mod secret_field;` 一行即可。
该模块自包含，没有其他模块引用，也没有界面或语言包改动，回退不影响
密钥引用、连接配置或其他功能。
