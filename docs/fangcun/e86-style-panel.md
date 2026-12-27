# E86 对象样式卡片与检索规则（Issue #303）

- 日期：2026-12-27
- 基线：`origin/main` `0c1bd0f`
- 分支：`feat/e86-style-panel`
- 检索模型 `apps/tracedraw/src/style_panel.rs`
- 界面入口 `apps/tracedraw/src/ui/dockers2.rs` 和 `apps/tracedraw/src/ui/dockers2/style_cards.rs`
- 规格来源：Issue #303「样式资源面板」与任务书

## 范围与边界

打开「对象样式」面板，选中一个对象后点「新建样式」。新样式取自选区中的第一个对象，并与选中对象建立关联。面板顶部按名称搜索图稿中的样式。清空搜索即可恢复全部卡片。未选对象时仍可查看样式，创建、应用和更新按钮会停用。

卡片展示填充、轮廓和透明度缩略图，并为启用文字部分的样式列出字体与字号。可直接修改名称、切换样式包含的属性、应用到选区、从选区更新或加入共享库。更新会同步到已关联的对象。删除时先显示样式名与影响，确认后才解除关联，保留对象外观。删除图稿样式可撤销。移除共享库条目属于偏好设置变更，另有不可撤销的确认提示。

底层模型支持五种类别、类别筛选与通用应用目标。当前对象样式可以同时包含多种属性，因此面板按主要类别排序，搜索框匹配名称，应用时仍使用图稿的完整属性组合。没有增设图层预设或修改文件格式。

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

## 界面接入

- 面板按可用宽度显示一至四列。180 至 340 点宽时为单列，按钮与属性选项自动换行。空图稿保留创建入口、用途说明、默认属性和可用的共享样式。
- 检索按 `MAX_RESULTS` 分批调用 `StylePanel::build` 与 `search`，合并排序后保留原图稿索引。旧图稿中的同名样式、尚未编号的样式和过长名称都不会被覆盖或遗漏。搜索结果在查询、文档或修订变化时重新计算。
- 纯色和轮廓直接绘制，复杂填充复用填充编辑器的预览缓存。修改样式或撤销后，缩略图重新读取当前定义。
- 创建和应用复用 `App::new_style_from_selection` 与 `App::apply_style`，保留文字选区和旧文件编号行为。更新、名称与属性编辑、删除均使用 `Command::SetObjectStyles`。切换文档、撤销或替换待删样式后，原确认失效。
- 新文案使用 `docker.style_*` 语言键。图标按钮提供操作提示，禁用的选区操作仍可查看提示。

## 界面验证

使用离线虚构图稿运行下列命令，实际结果和两档渲染图随 PR 记录。

```sh
cargo test -p tracedraw --lib -- style_panel:: style_cards::tests styles::tests --test-threads=1
FANGCUN_SHOTS=/tmp/fangcun-e86 cargo test -p tracedraw --lib ui_pr398_shots -- --test-threads=1
```

| 测试 | 覆盖点 |
|---|---|
| `card_buttons_link_update_preview_confirm_and_undo` | 从空面板点击创建、应用、更新，检查已关联对象及缩略图颜色，再取消删除、确认删除并撤销 |
| `search_keeps_original_indices_and_legacy_styles` | 旧图稿中的同名未编号样式，搜索后点击第二张卡片，另检查超过 300 项与长名称 |
| `confirmation_does_not_follow_a_replaced_drawing_or_library_entry` | 更换图稿或替换共享库条目后不能沿用上一次确认 |
| `ui_pr398_shots` | 检查空状态和已有样式时的 180 至 340 点窄面板及 420 点双列，按需输出 100% 与 150% 软件渲染图 |

在原生窗口复核时，可再用文字对象更新普通样式，检查字符和段落选项首次出现时均已勾选；放入渐变填充，检查撤销后预览与关联对象一致。

## 回退

如需回退，撤销本 PR 的合并提交，一并还原对象样式入口、卡片组件、检索模型、模块声明与语言键。图稿格式和对象样式命令未改动。
