# E66 输入框建议浮层逻辑（Issue #283）

- 日期：2026-12-27
- 基线：`origin/main` `de6d676`
- 分支：`feat/e66-command-suggest`
- 实现：`apps/tracedraw/src/assistant/command_suggest.rs`（纯逻辑，不依赖界面、网络、时钟、线程或文件系统，可在 wasm32 上编译）
- 规格来源：Issue #283「助手输入框建议浮层」与任务书

## 范围与边界

本模块只提供助手输入框建议浮层背后的纯逻辑：光标处的触发识别（`/`、`@`
与普通关键字）、建议的过滤与排序（分为命令 / 对象 / 图层三组）、以及一套
带输入法（IME）组词守卫的键盘选择状态机。模块不渲染界面，不内置 24 个语言
包键，不改动任何既有面板；候选条目一律由宿主提供，模块不自行编造目录条目。

本次为 Draft，只新增逻辑模块与本文档，并仅在 `mod.rs` 注册一行；不改
`docs/features.md`、`DesignTasks-v1.1.csv`，也没有截图与语言包键（这些留到
后续 PR）。模块不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、
`Instant`、网络或线程。

## 触发规则

`detect_trigger(text, cursor) -> Option<SuggestQuery>` 以光标为界，取「结束于
光标的连续非空白字符」为一个 token（光标超出末尾则夹到末尾；落在字符中间则回退
到前一个字符边界），再看 token 的首字符决定触发类型：

| 触发 | `SuggestTrigger` | `code()` | 条件 | 查询文本 | 为空时 |
|---|---|---|---|---|---|
| `/` | `Slash` | `slash` | token 以 `/` 开头 | `/` 之后的剩余部分 | 平铺列出命令（查询为空） |
| `@` | `At` | `at` | token 以 `@` 开头 | `@` 之后的剩余部分 | 平铺列出对象（查询为空） |
| 关键字 | `Keyword` | `keyword` | token 不以 `/`、`@` 开头且非空 | 整个 token | 光标在空白后或行首，无触发 |

补充规则：

- 空白结束 token：`/cm` 后再输入空格变为 `/cm `，光标处 token 为空，返回
  `None`（浮层关闭）；`/cm x` 则开启新的关键字查询 `x`。
- 光标位于触发符之前（例如 `/cm` 且光标在 0）看不到 token，返回 `None`。
- token 中含任何控制字符（除空白外的 `\u{0001}`、`\u{007f}`、`\u{0000}` 等）时
  返回 `None`，不做静默截断。
- 查询文本按 `MAX_QUERY_CHARS`（字符数）截断；`SuggestQuery.range` 仍覆盖从
  触发符到光标的整段 token，因此确认某条建议时替换用户已输入的全部剩余文本。

## 排序规则

`filter_and_rank(candidates, query) -> Vec<Suggestion>`，按标签匹配，先分档再
按组、按候选顺序打破并列，输入相同则结果相同：

| 档位 | 含义 |
|---|---|
| 0 | 标签与查询完全相等（任何文字，包括中文） |
| 1 | 标签以查询开头（前缀匹配） |
| 2 | 标签在其它位置包含查询（子串匹配） |

- 前缀匹配排在与子串匹配之前；完全相等（英文大小写不敏感 ASCII，中文按相等
  判断）排在最前，中文同样可作为子串匹配。
- 同一档内先按组序（`Command` < `Object` < `Layer`，即枚举声明顺序），再按
  候选在宿主列表中的原始顺序。
- 空查询把全部候选列为第 0 档，于是结果按组序与候选顺序排列。
- 匹配对 ASCII 大小写不敏感；中文等其它脚本按普通子串比较。
- 排序后截断到 `MAX_SUGGESTIONS` 条，超出者从尾部确定性地丢弃。

## 键盘状态机

`SuggestState` 保存 `open`、`selected: Option<usize>`、候选列表与 `composing`
标志。`set_candidates` 接收已排好序的列表（截断到 `MAX_SUGGESTIONS`）：非空时
打开浮层并选中第 0 项，空列表则关闭并清空选择。

| 方法 | 按键 | 行为 |
|---|---|---|
| `set_candidates(Vec<Suggestion>)` | 宿主驱动 | 截断到上限，非空则打开并选中第 0 项，空则关闭 |
| `move_up()` | Up | 选中项上移一项；从第 0 项回绕到末项；无选择时选末项 |
| `move_down()` | Down | 选中项下移一项；从末项回绕到第 0 项；无选择时选首项 |
| `confirm() -> Option<Suggestion>` | Enter | 返回选中项的副本；未选中或浮层关闭时返回 `None` |
| `close()` | Esc | 关闭浮层并清空选择与候选 |
| `set_composing(bool)` | 宿主驱动 | 设置 / 清除 IME 组词标志 |

回绕与夹取说明：`move_up` / `move_down` 在首尾互相回绕；当浮层关闭或候选为空时
两者都不改变状态；当存在候选但无选择时，上移选末项、下移选首项（防御性行为）。
`confirm` 在浮层关闭或无选中时返回 `None`。

## IME 组词守卫

当 `composing` 为真时，`move_up`、`move_down`、`confirm`、`close` 全部被忽略，
状态（`open`、`selected`、候选、标志除外的内容）不改变，`confirm` 返回 `None`。
因此正在进行的输入法组词既不会触发建议，也不会确认或关闭浮层；宿主在组词开始
时调用 `set_composing(true)`，结束时调用 `set_composing(false)`。

## 有界大小

| 常量 | 值 | 含义 |
|---|---|---|
| `MAX_QUERY_CHARS` | 64 | 查询字符上限 |
| `MAX_SUGGESTIONS` | 8 | 一次排序返回的建议条数上限 |
| `MAX_ID_CHARS` | 64 | 建议 id 字符上限 |
| `MAX_LABEL_CHARS` | 120 | 标签字符上限 |
| `MAX_DETAIL_CHARS` | 160 | 详情字符上限 |
| `MAX_REPLACEMENT_CHARS` | 256 | 替换文本字符上限 |

## 接口

| 项 | 说明 |
|---|---|
| `SuggestTrigger` | `Slash`、`At`、`Keyword`；`code()` 返回稳定 snake_case |
| `SuggestGroup` | `Command`、`Object`、`Layer`（声明顺序即显示顺序）；`code()` |
| `Suggestion` | `id`、`label`、`detail: Option<String>`、`group`、`replacement` |
| `Suggestion::new(id, label, group, replacement)` | 校验并生成，超长 / 空 / 含控制字符返回 `SuggestError` |
| `Suggestion::with_detail(detail)` | 附加详情行，超长或含控制字符返回错误 |
| `SuggestionSource` | 宿主实现的候选目录接口：`candidates(trigger) -> Vec<Suggestion>` |
| `detect_trigger(text, cursor)` | 识别触发，返回 `Option<SuggestQuery>` |
| `SuggestQuery` | `trigger`、`query: String`（已截断）、`range: Range<usize>`（被替换的字节区间） |
| `filter_and_rank(candidates, query)` | 过滤、排序、截断后返回 `Vec<Suggestion>` |
| `SuggestState` | 键盘状态机：`new`、`is_open`、`selected`、`candidates`、`is_composing`、`set_composing`、`set_candidates`、`move_up`、`move_down`、`confirm`、`close` |
| `SuggestError` | 生成建议失败的原因，带稳定 `code()` 与英文 `Display`，实现 `std::error::Error` |

## 错误码

| 变体 | `code()` | 含义 |
|---|---|---|
| `SuggestError::EmptyId` | `empty_id` | id 去空白后为空 |
| `SuggestError::IdTooLong` | `id_too_long` | id 超过 `MAX_ID_CHARS` |
| `SuggestError::EmptyLabel` | `empty_label` | 标签去空白后为空 |
| `SuggestError::LabelTooLong` | `label_too_long` | 标签超过 `MAX_LABEL_CHARS` |
| `SuggestError::DetailTooLong` | `detail_too_long` | 详情超过 `MAX_DETAIL_CHARS` |
| `SuggestError::ReplacementTooLong` | `replacement_too_long` | 替换文本超过 `MAX_REPLACEMENT_CHARS` |
| `SuggestError::ControlCharacter` | `control_character` | 某字段含控制字符 |

`Display` 使用固定英文文案，不回显被拒的原始输入。

## 测试

`assistant::command_suggest::tests` 共 23 项，全部为纯逻辑测试，不联网、
不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `slash_trigger_reads_the_token_after_the_slash` | `/` 触发与查询、`range`、裸 `/` 空查询 |
| `at_trigger_reads_the_token_after_the_at_sign` | `@` 触发、查询与 `range` |
| `keyword_trigger_reads_the_whole_token` | 关键字触发、整 token 查询、空白后新 token |
| `empty_text_and_blank_text_give_no_trigger` | 空串、纯空白、`/cmd ` 后无触发 |
| `cursor_positions_are_deterministic` | 触发前光标、紧跟触发符、多字节中间、超末尾夹取 |
| `whitespace_ends_the_token` | 空格关闭、`/cm x` 新关键字、制表符关闭 |
| `the_query_is_bounded_to_the_character_limit` | 超长查询截断到 `MAX_QUERY_CHARS`，`range` 覆盖整段 |
| `control_characters_are_refused` | `\u{0001}`、`\u{007f}`、`\u{0000}` 一律拒绝 |
| `prefix_matches_rank_above_substring_matches` | 完全相等 > 前缀 > 子串 |
| `exact_matches_rank_above_chinese_prefix_and_substring` | 中文完全相等 > 前缀 > 子串 |
| `chinese_text_matches_as_a_substring` | 中文按子串命中，非中文不误配 |
| `ties_break_by_group_then_candidate_order` | 同档按组序（命令/对象/图层）再按候选顺序 |
| `results_are_truncated_to_the_limit` | 超过 `MAX_SUGGESTIONS` 截断且保留最靠前者 |
| `an_empty_candidate_list_ranks_to_nothing` | 空候选返回空 |
| `move_up_and_down_wrap_and_clamp` | 上下回绕、无选择与空候选不变 |
| `enter_confirms_the_selected_item` | Enter 确认选中项 |
| `esc_closes_and_resets_the_overlay` | Esc 关闭并清空 |
| `enter_without_a_selection_returns_none` | 新建 / 已关闭 / 空候选确认返回 `None` |
| `composing_blocks_every_key_and_confirm` | 组词期间所有键与确认被忽略、状态不变 |
| `codes_and_group_codes_are_stable` | 触发码与组码稳定 |
| `error_codes_are_unique_and_snake_case` | 7 个错误码唯一、非空、snake_case |
| `error_display_and_error_trait_are_fixed_english` | `Display` 固定英文、实现 `Error`、`source` 为 `None` |
| `extreme_inputs_never_panic` | 超长文本、空文本、超末尾光标、多字节、空候选均不 panic |

## 接入方式

`apps/tracedraw/src/assistant/mod.rs` 在 `command_search` 之后注册一行：

```rust
pub mod command_suggest;
```

宿主流程建议：

1. 每次输入框文本或光标变化时，若非 IME 组词，调用
   `detect_trigger(&text, cursor)`；
2. 命中后用宿主自己的目录（实现 `SuggestionSource` 或直接给 `&[Suggestion]`）
   取候选，再 `filter_and_rank(&candidates, &query)`；
3. 把结果 `set_candidates` 进 `SuggestState`；
4. 键盘事件按 Up / Down / Enter / Esc 转发到 `move_up` / `move_down` /
   `confirm` / `close`；
5. IME 组词开始 / 结束时调用 `set_composing(true / false)`；
6. 确认某条后，用 `Suggestion.replacement` 替换 `SuggestQuery.range` 覆盖的
   文本。

后续 PR 再做浮层定位与渲染、无障碍名称（读屏标签）、24 个语言包键与截图，
本 PR 只交付上述纯逻辑。

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustfmt`、`clippy`、`rustc`），因此：

- 已完成：对照真实源码（`mod.rs` 模块列表风格、`command_search.rs` 的宿主
  提供候选与排序写法、`variables.rs` 的错误 `Display` / `Error` 写法）逐项复核
  签名与风格；逐段按编译器视角检查了所有权、借用、类型、`Option` 传播与测试
  断言；确认非测试代码无 `unwrap`、`expect`、`panic!`、`todo!`、
  `unimplemented!`，无对外部数据的裸索引，无 `std::fs`、时钟、网络或线程，
  未新增依赖，无 em dash，未改动其他模块。
- 未验证：真实编译与 `cargo test` 结果、`cargo clippy` 告警、`rustfmt` 格式、
  wasm32 构建；需云端 CI 运行以下命令确认（CI 为权威，本地不跑 cargo）：

```sh
cargo test -p tracedraw --lib assistant::command_suggest
cargo clippy --workspace --tests
cargo build -p tracedraw
```

## 可回退方法

删除 `apps/tracedraw/src/assistant/command_suggest.rs`、
`docs/fangcun/e66-command-suggest.md`，并移除
`apps/tracedraw/src/assistant/mod.rs` 中的 `pub mod command_suggest;` 一行即可。
模块自包含，没有其他模块引用，也没有界面或语言包改动，回退不影响命令搜索、
快速预设或其他功能。
