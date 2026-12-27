# E86 样式资源面板规则（Issue #303）

- 日期：2026-12-27
- 基线：`origin/main` `0c1bd0f`
- 分支：`feat/e86-style-panel`
- 实现：`apps/tracedraw/src/style_panel.rs`（纯逻辑，不依赖界面、语言包、时钟、文件系统、环境、线程或网络）
- 规格来源：Issue #303「样式资源面板」与任务书

## 范围与边界

样式资源面板列出可复用的填充、描边、文本、效果与图层预设样式，提供搜索框与类别筛选，并让用户把某个样式应用到选区。本模块只承载这些规则：一个样式条目是什么、条目属于哪个类别、查询与类别如何组合、行的显示顺序、空结果的含义、每个类别有多少条、样式应用到对象的哪一部分，以及某一行的一行摘要。

模块是纯逻辑的草稿（Draft）：不包含界面代码，不接入语言包，不修改任何面板文件，只新增本文件、`lib.rs` 中的 `mod style_panel;` 与本文档三处。宿主在构建界面时调用一次 `StylePanel::build`，随后用搜索框文本与所选类别调用 `StylePanel::search`，渲染有界的 `StyleMatch`；`counts_by_category` 供类别标签显示数量，`apply_target` 告诉宿主把选中的条目应用到什么部分，`preview_line` 给出某行有界的一行摘要。构建与搜索遇到坏输入都不 panic，而是返回 `StyleError`。

## 常量

| 常量 | 值 | 说明 |
|---|---|---|
| `MAX_STYLES` | `256` | 面板最多容纳的条目数 |
| `MAX_TAGS` | `8` | 单条样式最多携带的标签数 |
| `MAX_TAG_CHARS` | `24` | 单个标签最多字符数 |
| `MAX_NAME_CHARS` | `48` | 条目名称最多字符数 |
| `MAX_DESCRIPTION_CHARS` | `120` | 条目描述最多字符数 |
| `MAX_ID_CHARS` | `64` | 条目 id 最多字符数 |
| `MAX_QUERY_CHARS` | `64` | 搜索文本（去首尾空白后）最多字符数 |
| `MAX_RESULTS` | `100` | 搜索结果最多保留的条目数 |
| `MAX_PREVIEW_CHARS` | `80` | 一行摘要最多字符数 |

## 类别

`StyleCategory` 的声明顺序即类别标签与行排序使用的顺序。`id()` 返回稳定短码，`parse(&str)` 精确解析回原值（大小写与首尾空格都敏感），`index()` 为其在 `ALL` 中的位置。

| 类别 | `id()` | `index()` | 含义 |
|---|---|---|---|
| `Fill` | `fill` | 0 | 填充样式 |
| `Stroke` | `stroke` | 1 | 描边 / 轮廓样式 |
| `Text` | `text` | 2 | 文本样式 |
| `Effect` | `effect` | 3 | 效果样式 |
| `Layer` | `layer` | 4 | 图层预设 |

`StyleCategory::ALL` 共 5 项，`StyleCategory::COUNT = 5`，两者一致。

## 样式条目

`StyleEntry` 由一个 id、一个有界名称、一个类别、一个有界描述、一个 `builtin` 标记与一组有界标签组成。字段均为 `pub`，但通过 `StyleEntry::new` 或 `StylePanel::build` 校验后才会被采纳：

| 字段 | 类型 | 约束 |
|---|---|---|
| `id` | `String` | 非空、不含控制字符、不超过 `MAX_ID_CHARS` |
| `name` | `String` | 去空白后非空、不含控制字符、不超过 `MAX_NAME_CHARS` |
| `category` | `StyleCategory` | 五个类别之一 |
| `description` | `String` | 可为空、不含控制字符、不超过 `MAX_DESCRIPTION_CHARS` |
| `builtin` | `bool` | 是否为程序自带 |
| `tags` | `Vec<String>` | 不超过 `MAX_TAGS` 个，每个不含控制字符且不超过 `MAX_TAG_CHARS` |

`StyleEntry::new` 逐项校验并在任一不满足时返回对应的 `StyleError`；`StylePanel::build` 对传入的每个条目再做一次同样校验，因此直接构造的结构体字面量也会被拒绝。

## 构建与校验

`StylePanel::build(entries)` 依次完成：

1. 条目数超过 `MAX_STYLES` 返回 `TooManyStyles`。
2. 逐条校验字段（同 `StyleEntry::new`），失败返回相应错误。
3. 用集合检查 id 唯一，重复返回 `DuplicateId`。
4. 全部通过才返回面板；任何拒绝都不保留状态。

空列表 `build(Vec::new())` 得到合法的空面板，`is_empty()` 为真，`len()` 为 0。

## 搜索规则

`StylePanel::search(query, category)` 返回 `Result<StyleMatch, StyleError>`：

- **查询文本**：任何控制字符返回 `ControlChar`；去首尾空白后按字符计数，超过 `MAX_QUERY_CHARS` 返回 `QueryTooLong`。空查询（含纯空白）匹配所选类别的全部条目。
- **大小写**：ASCII 字母不区分大小写；中文及其他非 ASCII 字符按精确子串比较。以字节为基础比较时，合法 UTF-8 子串只会落在合法 UTF-8 字符串的字符边界上，且只对 ASCII 字节做小写化，故中文始终精确。
- **匹配字段**：查询是条目 `name`、`description` 或任一 `tags` 的子串即命中。
- **组合方式**：`category` 为 `Some` 时先按类别过滤，再与查询按「与」组合；`None` 时不按类别过滤。即类别与查询是 AND 关系。
- **空结果**：无命中即稳定的空状态，`StyleMatch::is_empty()` 为真，`total` 为 0，不是错误。矛盾搜索（如查询某词但类别里没有该词）同样给出稳定空状态。

## 排序规则

搜索结果按以下键依次升序，保证同一输入顺序确定：

1. `builtin` 在前：`true` 先于 `false`。
2. 类别：按 `StyleCategory` 声明顺序（`Fill` < `Stroke` < `Text` < `Effect` < `Layer`）。
3. 名称：按 ASCII 小写后的名称升序。
4. id：最后按 id 字符串升序打破平局。

排序对象是命中的副本，不改变面板存储顺序；`entries()` 仍按构建顺序返回。

## 应用目标

`StylePanel::apply_target(id)` 按 id 查找条目并映射到 `ApplyTarget`；未知 id 返回 `UnknownStyle`。

| 条目类别 | `ApplyTarget` | `id()` | 含义 |
|---|---|---|---|
| `Fill` | `Fill` | `fill` | 作为填充应用 |
| `Stroke` | `Stroke` | `stroke` | 作为描边应用 |
| `Text` | `Text` | `text` | 作为文本样式应用 |
| `Effect` | `Effect` | `effect` | 作为效果应用 |
| `Layer` | `Whole` | `whole` | 应用到整个对象（图层预设） |

## 有界输出

- `StyleMatch.entries` 最多 `MAX_RESULTS` 条；命中总数计入 `total`（即便被裁剪也照常计数）；命中数超过 `MAX_RESULTS` 时 `truncated = true`。
- `counts_by_category()` 返回长度 `StyleCategory::COUNT` 的数组，下标对应类别 `index()`，统计面板全部条目（不受搜索影响）。
- `preview_line(id)` 返回 `name (category): description` 形式的一行摘要（无描述时省略冒号部分），按 `MAX_PREVIEW_CHARS` 截断并以 `...` 结尾；因校验保证字段无控制字符，摘要恒为单行。未知 id 返回 `UnknownStyle`。
- 计数累加使用 `get_mut`，不使用原始下标；任何极端输入（超长查询、Unicode、emoji、未知 id、空面板）都不会 panic。

## 接口一览

| 项 | 说明 |
|---|---|
| `StyleCategory` | 类别枚举；`ALL`、`COUNT`、`id()`、`parse()`、`index()` |
| `ApplyTarget` | 应用目标枚举：`Fill`、`Stroke`、`Text`、`Effect`、`Whole`；`id()` |
| `StyleEntry` | 样式条目；`new(...)` 校验构造 |
| `StyleMatch` | 搜索答案：`entries`、`total`、`truncated`；`is_empty()` |
| `StylePanel` | 面板；`build(Vec<StyleEntry>)`、`entries()`、`len()`、`is_empty()`、`counts_by_category()`、`search(&str, Option<StyleCategory>)`、`apply_target(&str)`、`preview_line(&str)` |
| `StyleError` | 错误类型；`ALL`、`code()`、英文 `Display`、`std::error::Error` |

## 错误码

`StyleError` 共 12 个，短码唯一且为小写蛇形，`Display` 为固定英文、不回显用户输入。

| 变体 | `code()` | 说明 |
|---|---|---|
| `TooManyStyles` | `too_many_styles` | 条目数超过 `MAX_STYLES` |
| `EmptyId` | `empty_id` | id 为空 |
| `IdTooLong` | `id_too_long` | id 超过 `MAX_ID_CHARS` |
| `DuplicateId` | `duplicate_id` | 两个条目 id 重复 |
| `ControlChar` | `control_char` | 某文本字段含控制字符 |
| `EmptyName` | `empty_name` | 名称为空白 |
| `NameTooLong` | `name_too_long` | 名称超过 `MAX_NAME_CHARS` |
| `DescriptionTooLong` | `description_too_long` | 描述超过 `MAX_DESCRIPTION_CHARS` |
| `TooManyTags` | `too_many_tags` | 标签数超过 `MAX_TAGS` |
| `TagTooLong` | `tag_too_long` | 单个标签超过 `MAX_TAG_CHARS` |
| `QueryTooLong` | `query_too_long` | 搜索文本超过 `MAX_QUERY_CHARS` |
| `UnknownStyle` | `unknown_style` | 操作命名了不存在的 id |

## 测试

`style_panel::tests` 共 17 项，全部为本地构造，不联网、不读时钟、不访问文件。

| 测试 | 覆盖点 |
|---|---|
| `category_ids_are_stable_and_parse_back` | 类别 id 稳定、`parse` 可还原、`ALL`/`COUNT` 一致、非法 id 不解析 |
| `new_accepts_bounds_and_refuses_bad_fields` | 边界值接受；空 id、空名、超长 id/名/描述/标签、标签过多、控制字符分别拒绝 |
| `build_refuses_duplicates_and_too_many_entries` | 重复 id 拒绝、超过 `MAX_STYLES` 拒绝 |
| `build_accepts_valid_entries_and_reports_length` | 合法构建、`len`/`is_empty`、结构体字面量坏字段被拒、空面板合法 |
| `search_filters_by_category` | 仅类别过滤命中正确类别 |
| `search_is_ascii_case_insensitive_over_name` | 名称 ASCII 大小写不敏感（小写/混合/全大写） |
| `search_matches_chinese_substring_in_description_and_tags` | 中文子串在名称/描述/标签中精确匹配，未命中为空 |
| `search_combines_query_and_category_with_and` | 查询与类别按「与」组合 |
| `search_orders_builtin_first_then_category_name_id` | 行顺序：内置优先、再类别、再名称、再 id |
| `search_bounds_results_and_sets_truncated` | 命中上限裁剪、`truncated` 标志、小结果不裁剪 |
| `counts_by_category_counts_every_entry` | 各类别计数正确、计数总和等于条目数、空面板全零 |
| `empty_panel_gives_the_empty_state` | 空面板稳定空状态，空查询仍为空不报错 |
| `apply_target_maps_categories_and_refuses_unknown` | 五个类别映射到正确目标、未知 id 拒绝、目标 id 稳定 |
| `preview_line_is_bounded_and_single_line` | 摘要含名称与类别、超长截断并以 `...` 结尾、未知 id 拒绝 |
| `query_bounds_and_control_are_refused` | 查询边界接受/拒绝、控制字符拒绝、纯空白可接受 |
| `error_codes_are_unique_and_messages_are_english` | 错误码唯一、`Display` 固定英文、实现 `std::error::Error` |
| `extreme_inputs_never_panic` | 超长查询、Unicode/emoji、未知 id、各类别搜索均不 panic |

以上 17 行与 17 个 `#[test]` 一一对应：`new_accepts_bounds_and_refuses_bad_fields` 覆盖条目边界与坏字段校验，`build_accepts_valid_entries_and_reports_length` 覆盖构建成功与结构体字面量被拒。

## 集成计划

1. 面板向 `StylePanel::build` 传入当前样式列表（内置 `builtin = true`，用户样式 `builtin = false`），构建失败时记录日志并退化为不展示样式，不影响绘图。
2. 搜索框文本与类别标签分别传入 `search(query, category)`；空查询配合某类别即「列出该类全部样式」。
3. 类别标签数量取自 `counts_by_category()`，与 `StyleCategory::ALL` 一一对应。
4. 双击或回车应用时，先 `apply_target(id)` 得到 `ApplyTarget`，再由宿主把对应样式属性组装成 `tracedraw_core::Command` 经 `Engine::run` 应用，符合「一切皆命令」。
5. 行的悬停提示与列表摘要使用 `preview_line(id)`，保证有界与单行。
6. 用户可见文案统一走 i18n 表（`docs/i18n.md`），本模块不含任何界面字符串。

## CI 说明

- 代码为纯逻辑，`cargo build -p tracedraw`、`cargo clippy --workspace -D warnings` 与 `cargo test --workspace` 应保持无警告通过（本地与 CI 均使用固定工具链 1.97.0）。本次按任务要求未运行 cargo，仅静态自查。
- 模块无 `std::fs`/`std::env`/`std::process`/`std::thread`/`std::net`/`Instant`/`SystemTime`，可在 `wasm32-unknown-unknown` 下原样编译。
- 非测试代码无 `unwrap`/`expect`/`panic!`/`todo!`/`unimplemented!`，无原始下标访问，`edition 2021`，全英文注释与代码，无破折号（em dash）。

## 回退

回退整分支合并即可：删除本模块、`lib.rs` 的 `mod style_panel;` 与本文档三处。因未改动任何现有面板，回退不会影响其他功能；不要只删除模块而留下 `mod` 声明或面板引用，否则会编译失败。
