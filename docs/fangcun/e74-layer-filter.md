# E74 图层面板搜索与类型筛选（Issue #291）

- 日期：2026-12-27
- 基线：`origin/main` `de6d676`
- 分支：`feat/e74-layer-filter`
- 实现：`apps/tracedraw/src/layer_filter.rs`（纯逻辑，不依赖界面、语言包、时钟、文件系统或网络）
- 规格来源：Issue #291「图层面板搜索框与类型筛选栏」与任务书

## 范围与边界

为图层面板的搜索框和类型筛选栏提供规则：按名称筛选图层与对象、把名称搜索与
类型开关组合、明确报告空结果、清空回到全部、保留层级或说明扁平结果。本模块
只有逻辑，没有界面渲染，不新增 24 种语言包键，不改动共享入口
（`ui/theme.rs`、`settings.rs`、`ui/dockers.rs`）。本次 PR 保持 Draft，只新增
逻辑模块。

本模块只读文档：`filter_document` 接收 `&Document`，从不接收 `&mut Document`，
也不保存任何对象引用；返回结果只含稳定的 id 与有界字符串，宿主据此渲染。

不在本次范围：图层面板的界面绘制、按钮与搜索框本身、高亮与滚动、空状态的
文案与截图、多语言键、主版（master）图层（第一版只遍历各页面自身的图层，
主版图层不参与筛选）。

## 接口

| 项 | 说明 |
|---|---|
| `MAX_QUERY_CHARS` | 搜索框文本（去首尾空白后）允许的最多字符数，`64` |
| `MAX_RESULTS` | 结果最多保留的条目数，`200` |
| `MAX_PATH_DEPTH` | 单个条目保留的祖先层数上限，`8` |
| `MAX_NAME_CHARS` | 展示用名称（对象、图层、路径片段）最多字符数，`80`，超出截断并以 `...` 结尾 |
| `Family` | 对象类别标签：`Text`、`Shape`、`Image`；`id()` 返回稳定短码 |
| `LayerFilterKind` | 类型开关：`Text`、`Shape`、`Image`、`Locked`、`Unlocked`、`Hidden`、`Visible`；`ALL`、`id()`、`parse(&str)`、`family()` |
| `LayerFilter` | 筛选条件：`search: String`、`kinds: BTreeSet<LayerFilterKind>`、`flatten: bool`；`new()`、`clear(&self)`、`is_default()`、`with_search()`、`with_kind()`、`without_kind()`、`toggle()`、`with_flatten()` |
| `PathStep` | 祖先路径的一个片段：`kind`（`group` / `clip_frame` / `shape`）与有界 `name` |
| `MatchedShape` | 一条命中：`page`、`layer`、`layer_name`、`shape`（`ShapeId`）、`name`（有界）、`kind`（`Family`）、`locked`、`hidden`、`depth`、`path` |
| `LayerFilterResult` | 命中结果：`entries`（最多 `MAX_RESULTS`）、`total`（命中总数）、`truncated`（是否被裁剪）；`is_empty()` 为稳定的空状态 |
| `LayerFilterError` | 输入被拒绝的原因，带稳定短码 `code()` 与英文 `Display`，实现 `std::error::Error` |
| `filter_document(&Document, &LayerFilter)` | 返回 `Result<LayerFilterResult, LayerFilterError>` |

## 类型开关

| 开关 | `id()` | 含义 |
|---|---|---|
| `Text` | `text` | 文本对象（艺术文本、段落文本） |
| `Shape` | `shape` | 绘制对象（矩形、椭圆、多边形、曲线、组、剪裁框、表格、符号实例等一切非文本非位图对象） |
| `Image` | `image` | 放置的位图 |
| `Locked` | `locked` | 已锁定（对象自身锁定或所在图层锁定） |
| `Unlocked` | `unlocked` | 未锁定 |
| `Hidden` | `hidden` | 已隐藏（对象自身隐藏或所在图层隐藏） |
| `Visible` | `visible` | 可见 |

## 匹配规则

- **搜索文本**：先去掉首尾空白，再去掉空白后按字符计数，超过 `MAX_QUERY_CHARS`
  返回 `QueryTooLong`；含任何控制字符（如制表符、换行）返回 `QueryControlChar`。
  搜索文本为空时匹配全部。
- **大小写**：ASCII 字母不区分大小写；中文及其他非 ASCII 字符按精确子串匹配。
  以字节为基础比较时，合法的 UTF-8 子串只能落在合法 UTF-8 字符串的字符边界上，
  且只对 ASCII 字节做小写化，因此中文始终精确比较。
- **名称来源**：一个对象命中搜索，当查询是其自身名称的子串，或其所处图层名称的
  子串。即搜索某图层名会带出该图层上的对象。
- **组合方式**：类别开关（`Text` / `Shape` / `Image`）之间是「或」；状态开关
  （`Locked` / `Unlocked` / `Hidden` / `Visible`）按「与」逐个生效；类别、状态
  再与名称搜索按「与」组合。空筛选（无搜索、无开关）匹配全部。
- **矛盾状态**：例如同时打开 `Locked` 与 `Unlocked`，没有任何对象能同时满足，
  结果是稳定的空状态，不是错误。
- **不回声无界输入**：结果里只放对象自身的名称、图层名称与祖先名称，且都按
  `MAX_NAME_CHARS` 截断，从不把查询串原样回显。

## 层级与扁平

- 遍历按绘制顺序（页面顺序、图层从下到上、对象从下到上），包括组与剪裁框内的
  子对象；组内子对象与剪裁框内容都会逐一报告，并带上其祖先路径。
- `flatten = false`（默认）：保留层级。每个命中的 `path` 记录外层到内层的组/剪裁框，
  `depth` 为其祖先层数（受 `MAX_PATH_DEPTH` 限制），宿主可据此构建树形列表。
- `flatten = true`：扁平结果。清空 `path`，`depth` 记 0，条目仍按绘制顺序排列，
  宿主得到一张平铺列表。
- 祖先路径只含组与剪裁框，图层信息由每个条目的 `layer` 与 `layer_name` 表达。

## 有界输出

- 命中总数计入 `total`，即便被裁剪也照常计数；`entries` 最多 `MAX_RESULTS` 条。
- 路径超过 `MAX_PATH_DEPTH` 时只保留最近的若干祖先，并置 `truncated = true`。
- 命中数超过 `MAX_RESULTS` 时同样置 `truncated = true`。两种情况都不会 panic。
- 遍历使用显式栈而非递归，避免深层嵌套组导致的栈溢出。

## 错误码

| `LayerFilterError` | `code()` | 说明 |
|---|---|---|
| `QueryTooLong` | `query_too_long` | 去空白后搜索文本超过 `MAX_QUERY_CHARS` |
| `QueryControlChar` | `query_control_char` | 搜索文本含控制字符 |

两条短码唯一且稳定；`Display` 是固定英文，不回显用户输入；实现 `std::error::Error`。

## 测试

`layer_filter::tests` 共 16 项，全部用本 crate 真实的 `Document` / `App::headless()`
接口构造小文档，不联网、不读时钟、不访问文件。

| 测试 | 覆盖点 |
|---|---|
| `the_default_filter_matches_everything_in_drawing_order` | 默认筛选匹配全部，顺序为绘制顺序 |
| `name_search_is_ascii_case_insensitive` | ASCII 大小写不敏感（小写、混合、全大写） |
| `chinese_substring_matches_exactly` | 中文整串与子串精确匹配，未命中为空 |
| `a_missing_match_gives_the_empty_state` | 无命中即稳定空状态 |
| `a_family_toggle_alone_keeps_only_its_family` | 单个类别开关（文本/图像/形状） |
| `a_family_toggle_and_the_search_combine_with_and` | 类别开关与搜索按「与」组合 |
| `clear_gives_back_the_default_and_everything_matches` | `clear()` 回到默认并匹配全部；`toggle` 两次复原 |
| `locked_and_hidden_toggles_select_their_state` | 锁定/隐藏/未锁/可见筛选，含图层级锁定 |
| `the_hierarchy_is_kept_unless_flattened` | 保留层级（path、depth）与扁平（path 空、depth 0）对比 |
| `bounds_and_truncation_hold_without_panicking` | 结果上限、路径深度截断、超长名称有界，均不 panic |
| `oversized_and_control_queries_are_refused` | 超长与含控制字符查询被拒，边界与纯空白可接受 |
| `error_codes_are_unique_and_snake_case` | 错误短码唯一且为小写蛇形 |
| `errors_display_fixed_english_and_are_std_errors` | `Display` 固定英文、实现 `std::error::Error` |
| `every_kind_has_a_stable_id_that_parses_back` | 每个类型开关 id 稳定且可 `parse` 回原值，`ALL` 共 7 项 |
| `an_empty_document_gives_the_empty_state` | 空文档（无页面、或空页面）不 panic 且为空状态 |
| `a_headless_app_document_filters_through_the_real_api` | 通过 `App::headless()` 真实建对象并按名/类别筛选 |

## 接入方式

`apps/tracedraw/src/lib.rs` 在 `mod last_style;` 之后加一行：

```rust
mod layer_filter;
```

后续界面 PR（本次不做）在对象/图层停靠面板里：

1. 搜索框把文本写入 `LayerFilter.search`，`filter_document` 返回结果后渲染列表。
2. 类型筛选栏把每个开关映射到 `LayerFilterKind`，用 `toggle` / `with_kind` 维护
   `kinds`；「清空」按钮用 `clear()` 取回默认筛选。
3. 对命中的 `MatchedShape` 做高亮与滚动定位（按 `page`、`layer`、`shape`）。
4. `is_empty()` 为真时显示空状态提示；`truncated` 为真时提示结果已裁剪。
5. 24 种语言的文案键与窄面板截图放到后续 PR，届时按 `docs/i18n.md` 增加。

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustc`、`clippy`、`rustfmt`），因此：

- 已完成：对照真实源码核对了 `Document` / `Page` / `Layer` / `Shape` / `ShapeKind`
  的字段与变体、`App::headless()` 与 `App::run` / `new_shape` 的用法、
  `lib.rs` 的模块注册风格；逐段按编译器视角检查了所有权与借用（显式栈引用、
  临时变量先绑定再借用）、结构体字面量字段齐全、无重名局部变量、无对用户或
  文件数据的裸索引；确认非测试代码没有 `unwrap`、`expect`、`panic!`、`todo!`、
  `unimplemented!`，没有 `std::fs`、时钟或网络调用，没有 em dash。
- 未验证：真实编译、`cargo test` 运行结果、`cargo clippy --workspace --tests`
  告警与 wasm32 构建；需云端 CI 运行下列命令确认。

```sh
cargo test -p tracedraw --lib layer_filter
cargo clippy --workspace --tests
cargo build -p tracedraw
```

## 可回退方法

删除 `apps/tracedraw/src/layer_filter.rs` 与 `docs/fangcun/e74-layer-filter.md`，
并移除 `apps/tracedraw/src/lib.rs` 中的 `mod layer_filter;` 一行即可。该模块自包含，
没有其他模块引用，也没有界面或语言包改动，回退不影响其他功能。
