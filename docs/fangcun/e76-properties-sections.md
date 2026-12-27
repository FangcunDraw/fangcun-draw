# E76 属性面板分区卡片与面板内搜索（Issue #293）

- 日期：2026-12-27
- 基线：`origin/main` `606ae6e`
- 分支：`feat/e76-properties-sections`
- 实现：`apps/tracedraw/src/properties_sections.rs`（纯逻辑，不依赖界面、网络、时钟或文件系统）
- 规格来源：Issue #293「属性面板分组卡片与面板内搜索」与任务书

## 范围与边界

属性面板把选中对象的设置画成一列可折叠卡片：外观、变换、文字、轮廓、
填充、透明度、圆角、效果，以及只读的摘要卡片（二维码对象另有二维码卡片）。
本模块只实现这些卡片背后的纯逻辑，不做任何绘制：

- 分区定义及其稳定标识（`Appearance`、`Transform`、`Text`、`Effects` 等，
  详见下表），每张卡片的折叠状态按会话记忆；
- 对属性名称与标签做有界搜索，返回按所属分区归组的匹配结果，并给出第一条
  匹配在标签内的字节高亮范围；
- 按分区计算的“重置范围”，宿主据此执行一次编辑、产生一步撤销；
- 全部输入有界，任何调用都不会 panic。

本 PR 为 Draft，只新增逻辑模块，因此没有界面、没有截图、没有 24 种语言包，
也未改动 `ui/theme.rs`、`settings.rs`、`ui/dockers.rs`。卡片渲染、搜索框、
语言键与窄面板截图留待后续 PR（见“接入方式”）。

允许改动的文件恰好三个：

1. 新增 `apps/tracedraw/src/properties_sections.rs`
2. 编辑 `apps/tracedraw/src/lib.rs`，只增加一行 `mod properties_sections;`
3. 新增本文档 `docs/fangcun/e76-properties-sections.md`

## 分区与属性表

### 分区（`SectionId`）

| 变体 | `id()` | 含义 |
|---|---|---|
| `Appearance` | `appearance` | 外观：不透明度、颜色 |
| `Transform` | `transform` | 变换：位置、尺寸、旋转、倾斜 |
| `Text` | `text` | 文字：段落与字符（面板的 Character 卡） |
| `Outline` | `outline` | 轮廓：线宽、斜接、极细线 |
| `Fill` | `fill` | 填充：类型与几何 |
| `Transparency` | `transparency` | 透明度：均匀与填充透明度 |
| `Corners` | `corners` | 圆角：圆角样式与偏移 |
| `Effects` | `effects` | 效果：位图与矢量效果 |
| `Qr` | `qr` | 二维码生成设置 |
| `Summary` | `summary` | 只读摘要，无可重置项 |

`SectionId::ALL` 按面板绘制顺序排列上述 10 个分区。`Summary` 不拥有任何
属性，用来演示“无内容可重置返回空列表”的情况。

### 属性（`PropertyId`）

属性目录为有界静态表 `PropertyId::ALL`（31 项，`MAX_PROPERTIES = 64`）。
每项给出机读名 `name()`、显示标签 `label()`、语言键占位 `label_key()` 与
所属分区 `section()`。机读名唯一。

| 分区 | `name()` | `label_key()` |
|---|---|---|
| Transform | `position_x` | `docker.x` |
| Transform | `position_y` | `docker.y` |
| Transform | `width` | `docker.w` |
| Transform | `height` | `docker.h` |
| Transform | `rotation` | `docker.rotation` |
| Transform | `skew` | `docker.skew` |
| Appearance | `opacity` | `docker.object_opacity` |
| Appearance | `colour` | `docker.colour` |
| Outline | `outline_width` | `docker.line_width_mm` |
| Outline | `outline_colour` | `docker.outline` |
| Outline | `miter_limit` | `docker.miter_limit` |
| Outline | `hairline` | `docker.hairline` |
| Fill | `fill_type` | `docker.fill` |
| Fill | `fill_blur` | `docker.fill_blur` |
| Fill | `fill_grow` | `docker.fill_grow` |
| Fill | `invert_colours` | `docker.invert_colours` |
| Transparency | `transparency` | `docker.transparency` |
| Transparency | `fill_transparency` | `docker.fill_transparency` |
| Corners | `corner_radius` | `toolbar.relative_corners` |
| Corners | `corner_offset` | `docker.centre_offset` |
| Corners | `corners_together` | `toolbar.corners_together` |
| Text | `paragraph` | `docker.paragraph` |
| Text | `more_character` | `docker.more_character` |
| Text | `letter_case` | `edit_text.case` |
| Effects | `effect_blur` | `docker.fx` |
| Effects | `layer_effects` | `docker.props_layer_effects` |
| Effects | `effect_amplitude` | `docker.amplitude_pct` |
| Qr | `qr_error_correction` | `qr.ec` |
| Qr | `qr_margin` | `qr.margin` |
| Qr | `qr_pixel_size` | `qr.pixel_size` |
| Qr | `qr_dark_fill` | `qr.dark_fill` |

`label()` 里的文字是本模块为测试提供的占位标签（中英文并列），真实显示文本
将来由 `label_key()` 对应的语言键提供。`label_key()` 只是占位字符串，需要
在后续 PR 中补入 i18n 表。

## 折叠记忆

- `PropertySectionModel::new()` 默认所有分区展开（`collapsed` 为空）。
- `set_collapsed(section, bool)` 折叠或展开；同一分区最多存一次，越界
  （超过 `MAX_COLLAPSED`）不再增加。
- `toggle(section)` 在折叠与展开之间切换；`is_collapsed(section)` 查询；
  `collapsed_count()` 返回折叠数量；`collapsed_sections()` 按折叠先后返回。
- 折叠状态按会话记忆：它存在本模型里（宿主在程序运行期间持有一个），
  **不写入磁盘、不跨程序启动保留**。关闭再打开面板，同一会话内状态不变。

## 搜索与高亮规则

`search(&self, query) -> Result<SearchResult, SectionError>`

- 匹配对象：每条属性的机读名 `name()` 与显示标签 `label()`。
- 匹配方式：ASCII 不区分大小写（`OPACITY` 与 `opacity` 等价）；含非 ASCII
  字符（中文）时按精确子串匹配（`不透` 命中“不透明度”）。
- 结果按所属分区归组，组顺序遵循 `SectionId::ALL`；每组 `count` 与
  `properties` 有界（`MAX_MATCHES = 64`）。
- 每组 `highlight` 是第一条匹配在 **`label()` 内** 的字节范围 `start..end`
  （`end` 不含，起止均为字符边界）。若第一条匹配仅由机读名命中、标签内不含
  查询，则该组 `highlight` 为 `None`。
- 空白查询（空串、纯空白）返回空结果（`is_empty = true`，无组、`total = 0`）。
- 查询含控制字符返回 `QueryControlChar`；查询字符数超过 `MAX_QUERY_CHARS = 64`
  返回 `QueryTooLong`。两者均在读取目录前拒绝，不回显任何输入。
- 搜索只读不写：**不改变任何分区的折叠状态**（`&self` 保证）。

高亮范围的字节计算：ASCII 折叠（`to_ascii_lowercase`）不改变字节长度，
故得到的偏移在原始标签中依然有效；中文按原样 `find`。

## 重置范围与一步撤销语义

`reset_scope(&self, section) -> Result<Vec<PropertyId>, SectionError>`

- 返回该分区内“一次重置会恢复”的属性 id 列表，按面板绘制顺序，有界于
  `MAX_PROPERTIES`。
- 语义：**宿主把这份列表当作一次编辑执行，只产生一步撤销**。本模块只给出
  列表，从不改动文档，也不进入撤销栈。
- 无可重置项的分区（只读的 `Summary`）返回**空列表且不是错误**。
- 读取折叠状态与搜索都不会改动折叠记忆。

## 有界常量

| 常量 | 值 | 含义 |
|---|---|---|
| `MAX_QUERY_CHARS` | 64 | 查询字符上限（按字符计，中英文同等） |
| `MAX_MATCHES` | 64 | 单分区最多报告的匹配数 |
| `MAX_PROPERTIES` | 64 | 目录及单次结果最多属性数 |
| `MAX_COLLAPSED` | 16 | 折叠映射上限（不小于分区数，留余量） |

## 接口表

| 项 | 说明 |
|---|---|
| `SectionId` | 分区枚举；`ALL`、`id()`、`parse(&str) -> Result<SectionId, SectionError>` |
| `PropertyId` | 属性枚举；`ALL`、`name()`、`label()`、`label_key()`、`section()` |
| `Highlight` | 高亮范围：`start: usize`、`end: usize`（标签内字节，端不含） |
| `SectionMatch` | 单分区结果：`section`、`count`、`properties: Vec<PropertyId>`、`highlight: Option<Highlight>` |
| `SearchResult` | 搜索结果：`groups: Vec<SectionMatch>`、`total`、`is_empty` |
| `SectionError` | 错误：`code()`、英文 `Display`、实现 `std::error::Error` |
| `PropertySectionModel` | 模型本体 |
| `PropertySectionModel::new()` | 全部分区展开的默认模型 |
| `sections()` | 按绘制顺序返回全部分区 |
| `is_collapsed(section)` | 是否折叠 |
| `set_collapsed(section, bool)` | 设置折叠状态（有界） |
| `toggle(section)` | 切换折叠状态 |
| `collapsed_count()` | 折叠数量 |
| `collapsed_sections()` | 折叠分区（按折叠先后） |
| `search(&self, query)` | 搜索并归组、给高亮（不改变折叠） |
| `reset_scope(&self, section)` | 该分区重置将恢复的属性列表 |

## 错误码

`SectionError::code()` 为稳定 snake_case，`Display` 为固定英文说明，不回显
任何输入：

| 变体 | `code()` | 说明 |
|---|---|---|
| `QueryTooLong { max }` | `query_too_long` | 查询超过 `max` 个字符 |
| `QueryControlChar` | `query_control_char` | 查询含控制字符 |
| `UnknownSection` | `unknown_section` | 文本不对应任何已知分区 |

三个错误码互不相同且非空；每个错误都实现 `std::error::Error`。

## 测试

`properties_sections::tests` 共 15 项，全部为纯逻辑测试，不联网、不读时钟、
不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `section_catalogue_round_trips_and_is_unique` | 分区 `id()` 唯一且 snake_case，`parse(id())` 往返一致 |
| `property_catalogue_maps_every_property_to_a_section` | 每条属性映射到 `ALL` 内分区，机读名唯一，标签与键非空，目录有界 |
| `a_new_model_expands_every_section` | 新建模型全部分区展开，`collapsed_count` 为 0，与 `default()` 相等 |
| `set_get_toggle_and_remembered_state` | 设置/查询/切换与记忆，重复设置不重复入表 |
| `the_collapse_map_is_bounded` | 折叠全部分区后数量等于分区数且不超过 `MAX_COLLAPSED` |
| `search_is_ascii_case_insensitive` | `OPACITY` 与 `opacity` 等价命中，高亮 0..7 |
| `search_matches_chinese_by_exact_substring` | 中文 `不透` 精确命中，标签内高亮 8..14 |
| `search_groups_by_section_with_counts_and_first_highlight` | 多分区归组、顺序、每组计数、首条高亮、合计 |
| `an_empty_search_returns_an_empty_result` | 空白查询与无匹配都返回空结果 |
| `query_bounds_and_control_chars_are_refused` | 控制字符、超长查询被拒，恰好 64 字通过 |
| `search_does_not_change_the_collapse_state` | 搜索前后折叠状态不变 |
| `reset_scope_lists_section_properties_and_empty_scope` | 分区重置列表正确，`Summary` 返回空列表（非错误） |
| `an_unknown_section_is_refused` | `parse` 拒绝未知/空/大写 id |
| `error_codes_and_messages_are_unique` | 三个错误码唯一非空，`Display` 非空，实现 `Error` |
| `extreme_input_does_not_panic` | 巨长查询、混合文字、组合符、控制字符、垃圾 id、逐分区重置切换均不 panic |

## 接入方式

后续 PR 把本模块接到界面，步骤如下（本 PR 不做）：

- 卡片渲染：用 `SectionId::ALL` 顺序绘制卡片，`is_collapsed`/`toggle` 决定
  展开与点击折叠，`collapsed_sections()` 可用于持久化到面板状态。
- 搜索框：界面输入经 `search` 得到 `SearchResult`，按 `groups` 定位分区卡片，
  用 `SectionMatch.highlight` 在标签内绘制高亮；空结果用 `is_empty` 提示。
- 重置按钮：按分区调用 `reset_scope` 取属性列表，交给宿主**一次编辑、一步撤销**。
- 24 种语言键：把上表 `label_key()` 与分区标题键补入 i18n 表（本 PR 仅占位）。
- 窄面板截图：在接入后用 `scripts/visual/` 在窄宽度下截图，确认卡片与搜索框
  不越界（本 PR 无界面，故无截图）。

云端可运行以下命令验证：

```sh
cargo test -p tracedraw --lib properties_sections
cargo clippy --workspace --tests
cargo build -p tracedraw
```

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustfmt`、`clippy`、`rustc`），因此：

- 已完成：对照真实源码（`ui/dockers.rs` 的 `PROPERTIES_SECTIONS` 及属性
  语言键）核对分区与属性命名；按编译器视角逐段检查所有权、借用、类型与
  测试断言；确认非测试代码没有 `unwrap`、`expect`、`panic!`、`todo!`，
  没有对用户/文件数据的裸索引；没有 `std::fs`、`std::env`、`std::process`、
  时钟、网络或线程调用；没有 em dash；未改动其他模块或现有行为。
- 未验证：真实编译与 `cargo test` 运行结果、`cargo clippy --tests` 告警、
  `rustfmt` 格式检查、wasm32 构建；需云端 CI（pinned 1.97.0）运行上面的
  命令确认，CI 为权威结论。

## 可回退方法

删除 `apps/tracedraw/src/properties_sections.rs` 与
`docs/fangcun/e76-properties-sections.md`，并移除
`apps/tracedraw/src/lib.rs` 中的 `mod properties_sections;` 一行即可。该模块
自包含，没有其他模块引用，也没有界面或语言包改动，回退不影响属性面板、
其他 docker 或任何现有功能。
