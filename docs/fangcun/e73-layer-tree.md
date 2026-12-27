# E73 对象面板图层树（Issue #290）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e73-layer-tree`
- 实现：`apps/tracedraw/src/layer_tree.rs`（纯逻辑，不依赖界面、语言包、时钟、文件系统、线程或网络）
- 规格来源：Issue #290「对象面板图层树折叠展开」与任务书

## 范围与边界

对象面板把页面、图层与对象显示成一棵可折叠的缩进树。本模块只承载其背后的
规则：一份绘图如何变成一张有界的缩进行列表、哪些行可折叠、折叠状态如何在
多次重建之间记住。此处没有界面、没有语言包、没有时钟、没有文件访问、没有
网络，因此同一份代码可在桌面端与浏览器中运行。

本模块只读文档：`build` 接收 `&App` 并只调用 `app.doc()` 读取页面、图层与
对象，从不获取 `&mut Document`，也不保存任何对象引用；返回的行只含稳定的 id
与有界字符串，宿主据此渲染。页面本身不产生行；主版图层不在本版范围内。

## 行类型与缩进

`RowKind` 用稳定短码标识一行代表什么：

| `RowKind` | `code()` | 含义 |
|---|---|---|
| `Layer` | `layer` | 页面自带的一个图层 |
| `Group` | `group` | 组合对象 |
| `ClipFrame` | `clip_frame` | 剪裁框对象 |
| `Shape` | `shape` | 普通图形（矩形、椭圆、多边形、曲线、表格、符号实例） |
| `Text` | `text` | 文本对象 |
| `Image` | `image` | 放置的位图 |

缩进由 `TreeRow::depth` 表达：

- 页面自带的每个图层是 `depth = 0` 的行，按页面顺序、图层从下到上排列。
- 图层上的对象是 `depth = 1`，同层对象按绘制顺序（从下到上）排列。
- 组合的子对象、剪裁框的框与内容再各深一层，依此类推。
- 只有图层、组合、剪裁框是 `expandable = true` 的可折叠行；文本、位图与
  普通图形是叶子，`expandable = false`，`expanded = false`。
- 剪裁框的子行顺序为：先框对象，再依次是内容对象。

`TreeRow` 字段：`depth`、`kind`、`id`、`name`（有界，见 `MAX_NAME_CHARS`）、
`locked`、`hidden`、`selected`、`expandable`、`expanded`。其中 `locked` 与
`hidden` 具有继承性：处于锁定或隐藏的图层、组合、剪裁框内的对象也读作锁定
或隐藏。`selected` 来自 `App::selection`，图层行恒为 `false`。

`RowId` 是行的稳定身份，也是折叠表的键：`Layer(LayerId)` 或 `Shape(ShapeId)`。

## 折叠记忆

`LayerTree`（别名 `TreeState`）只记录被折叠的节点，未出现的 id 读作展开。

- `is_collapsed(id)`：未知或缺失的 id 读作 `false`（展开）。
- `set_collapsed(id, collapsed)`：折叠或展开。若 id 不是上一次 `build` 里出现
  的可折叠行，返回 `TreeError::UnknownNode`（未知对象、叶子、或已被折叠父节点
  隐藏的对象都属于未知）。
- `toggle(id)`：翻转折叠状态，检查同 `set_collapsed`。
- 折叠表以 `MAX_COLLAPSED` 为上限；折叠一个新节点将超出上限时返回
  `TreeError::CollapseLimit`，从而保证表有界。
- `build` 会刷新内部 `known` 集合（本次构建见到的可折叠 id），供上述方法校验。
  折叠状态跨重建保留；重建时若某折叠 id 已不存在，仅被忽略，不会报错。

## 有界输出

- `TreeRows::rows` 最多 `MAX_ROWS` 条；超出的行不再保存，`truncated = true`。
  `TreeRows::total` 仍统计绘图中的全部行数（含被裁剪部分）。
- 缩进超过 `MAX_DEPTH` 时，该层对象不再展开，结果置 `truncated = true`；最深
  的已出行恰为 `MAX_DEPTH`。裁剪是确定性的，不会 panic。
- 显示名按 `MAX_NAME_CHARS` 截断，超出以 `...` 结尾。
- 遍历使用显式栈，不使用递归，避免深层嵌套导致栈溢出。

## 接口

| 项 | 说明 |
|---|---|
| `MAX_ROWS` | 行数上限，`200` |
| `MAX_DEPTH` | 最大缩进层级，`32` |
| `MAX_NAME_CHARS` | 展示名最多字符数，`80`，超出截断并以 `...` 结尾 |
| `MAX_COLLAPSED` | 折叠表条目上限，`4096` |
| `RowKind` | 行类型：`Layer`/`Group`/`ClipFrame`/`Shape`/`Text`/`Image`；`ALL`、`code()` |
| `RowId` | 行身份：`Layer(LayerId)` 或 `Shape(ShapeId)` |
| `TreeRow` | 一行：`depth`、`kind`、`id`、`name`、`locked`、`hidden`、`selected`、`expandable`、`expanded` |
| `TreeRows` | 结果：`rows`（最多 `MAX_ROWS`）、`total`、`truncated`；`len()`、`is_empty()`、`row(index)`（越界返回 `None`，不 panic） |
| `TreeError` | 拒绝原因，带稳定短码 `code()`、英文 `Display`，实现 `std::error::Error` |
| `LayerTree`（别名 `TreeState`） | `new()`、`is_collapsed()`、`set_collapsed()`、`toggle()`、`build(&App) -> Result<TreeRows, TreeError>` |

## 错误码

| `TreeError` | `code()` | 说明 |
|---|---|---|
| `UnknownNode` | `unknown_node` | id 不是上一次构建中的可折叠行（未知对象、叶子、或被折叠父节点隐藏） |
| `CollapseLimit` | `collapse_limit` | 折叠新节点将超出 `MAX_COLLAPSED` |

两条短码唯一且稳定；`Display` 为固定英文，不回显用户输入；实现 `std::error::Error`。

## 测试

`layer_tree::tests` 共 19 项，全部用本 crate 真实的 `App::headless()` 接口构造
小文档（含图层、组合、剪裁框），不联网、不读时钟、不访问文件。

| 测试 | 覆盖点 |
|---|---|
| `rows_follow_pages_layers_and_drawing_order` | 页面/图层/绘制顺序；两个图层；对象自下而上 |
| `collapsing_a_group_hides_its_children` | 折叠组合隐藏其子对象，行与 `expanded` 正确 |
| `expanding_a_group_restores_its_children` | 展开恢复子对象 |
| `toggle_flips_the_collapsed_state` | `toggle` 翻转并反映到构建结果 |
| `flags_report_locked_hidden_and_selected` | 锁定、隐藏、选中三种标志 |
| `layer_state_propagates_to_its_objects` | 图层级锁定/隐藏传递到对象 |
| `clip_frame_listing_puts_the_frame_before_its_contents` | 剪裁框子行顺序与类型标签 |
| `depth_grows_with_each_enclosing_container` | 缩进随容器加深；叶子不可折叠 |
| `rows_are_bounded_and_marked_truncated` | `MAX_ROWS` 上限、`total` 统计、`truncated`、`row` 越界 |
| `deep_nesting_is_clipped_at_the_max_depth` | 超过 `MAX_DEPTH` 确定性裁剪，不 panic |
| `very_deep_nesting_does_not_overflow` | 300 层嵌套不爆栈（迭代遍历） |
| `long_names_are_bounded` | 超长名称按 `MAX_NAME_CHARS` 截断并以 `...` 结尾 |
| `unknown_and_leaf_nodes_are_refused` | 未知节点与叶子均被拒（`UnknownNode`） |
| `row_lookup_is_bounded` | `row(index)` 越界返回 `None`，不 panic |
| `error_codes_are_unique_and_snake_case` | 错误短码唯一、小写蛇形 |
| `errors_display_fixed_english_and_are_std_errors` | `Display` 固定英文、实现 `std::error::Error` |
| `every_row_kind_has_a_stable_code` | 每个 `RowKind` 短码稳定、唯一、`ALL` 共 6 项 |
| `a_document_with_no_objects_has_only_layer_rows` | 空文档只有图层行，不截断 |
| `a_headless_app_builds_through_the_real_api` | 用 `new_shape`/`SetShapeName`/`select` 走真实接口 |

## 界面与验证

对象面板用行模型区分对象类型及可展开节点，按可用宽度限制缩进和缩略图，
为名称、特效、眼睛和锁定按钮留出空间。展开状态、选择、缓存和拖放仍由原面板维护。
不在每帧构建整张树，也不会把可操作对象限制到 200 项。展开箭头表示容器，
叶节点显示类型图形，选中行带左侧色条。操作按钮支持键盘焦点，拖入位置带圆点及插入线。

运行 `cargo test -p tracedraw --lib -- layer_tree:: ui::objects_docker:: --test-threads=1`。
包含窄宽与深层缩进、键盘锁定和撤销、双击重命名和拖放。设置 `FANGCUN_SHOTS` 可重绘示例。
未在多个平台的原生窗口手动验收。回退本 PR 的合并提交即可。
