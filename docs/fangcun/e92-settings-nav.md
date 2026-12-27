# E92 设置面板导航（Issue #309）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e92-settings-nav`
- 实现：`apps/tracedraw/src/settings_nav.rs`（纯逻辑，不依赖界面渲染、网络、时钟或文件系统）
- 规格来源：Issue #309 与任务书

## 范围与边界

为设置面板提供左侧分类导航与右侧内容卡片的纯逻辑模型：分类目录、选中分类联动、
覆盖全部设置条目的搜索（过滤并跳转到所属分类与条目）、单项重置元数据，以及窄窗
时堆叠导航的宽度阈值。

本模块只做数据与判定，不渲染任何界面，不读文件、不读环境、不读时钟、不联网、
不起线程，因此可在 wasm32 上编译，也能在没有运行界面的情况下测试。本次不改
`settings.rs`，不改 `ui/theme.rs`；界面接入、24 种语言包与截图留待后续 PR。

重置由宿主执行：`reset_target` 只给出条目所属分类与默认值描述，宿主按普通设置保存
流程持久化该默认值。单项重置只恢复所指定的那一个条目，绝不改动其他条目。由用户
数据支撑的条目（已保存的助手预设、已安装插件）标记为 `resettable = false`，宿主
保留其数据而不覆盖。

## 分类与条目

分类按导航顺序排列，`SettingsCategory::ALL` 固定为下表顺序，`id()` 为稳定的
snake_case 标识，`parse()` 由标识还原分类，`label()` 与 `i18n_key()` 为有界显示名
与稳定语言键。

| 顺序 | 分类 | `id()` | 显示名 | 语言键 |
|---|---|---|---|---|
| 1 | General | `general` | General | `settings.category.general` |
| 2 | Appearance | `appearance` | Appearance | `settings.category.appearance` |
| 3 | Tools | `tools` | Tools | `settings.category.tools` |
| 4 | Documents | `documents` | Documents | `settings.category.documents` |
| 5 | Assistant | `assistant` | Assistant | `settings.category.assistant` |
| 6 | Plugins | `plugins` | Plugins | `settings.category.plugins` |
| 7 | Shortcuts | `shortcuts` | Shortcuts | `settings.category.shortcuts` |

每个 `SettingsItem` 含稳定的 `SettingsItemId`（包裹设置键，尽量与 `settings.rs` 里
真实字段同名）、分类、有界显示标签、标签语言键、默认值描述与是否可重置。目录条目
总数受公开常量 `MAX_ITEMS`（64）约束。下表为全部 37 个条目。

| 设置键 | 分类 | 标签 | 默认值 | 可重置 |
|---|---|---|---|---|
| `language` | General | Interface language | Follows the system language | 是 |
| `interface_terms` | General | Interface terms (界面用语) | No custom terms | 是 |
| `show_welcome_on_start` | General | Welcome screen at start | On | 是 |
| `show_splash` | General | Splash screen | On | 是 |
| `splash_seconds` | General | Splash screen least time | 0 seconds | 是 |
| `assistant_panel` | General | Assistant panel offered | On | 是 |
| `show_new_document_dialog` | General | New document dialog | On | 是 |
| `recent_documents` | General | Recent documents kept | 10 | 是 |
| `macros_keep_going` | General | Macros keep going | On | 是 |
| `hardware_acceleration` | General | Hardware acceleration | On | 是 |
| `gpu_effects` | General | GPU effects | Off | 是 |
| `desktop_rgb` | Appearance | Desktop colour | White | 是 |
| `ui_size` | Appearance | Interface size | 100 percent | 是 |
| `sharp_ui` | Appearance | Sharp interface | Off | 是 |
| `symbol_handles_blue` | Appearance | Blue handles on symbols | Off | 是 |
| `tall_number_boxes` | Appearance | Taller number boxes | Off | 是 |
| `value_bars` | Appearance | Number boxes as value bars | Off | 是 |
| `graduated_sliders` | Appearance | Sliders beside number boxes | Off | 是 |
| `help_strip` | Appearance | Help strip | Off | 是 |
| `effect_rows_alike` | Appearance | Effect rows alike | Off | 是 |
| `nudge_mm` | Tools | Nudge distance | 2.54 mm | 是 |
| `super_nudge_mm` | Tools | Super nudge distance | 5.08 mm | 是 |
| `micro_nudge_mm` | Tools | Micro nudge distance | 0.254 mm | 是 |
| `wheel_zooms` | Tools | Mouse wheel zooms | On | 是 |
| `similar_tolerance` | Tools | Select similar tolerance | 10 percent | 是 |
| `crop_picture_pixels` | Tools | Crop picture pixels | On | 是 |
| `outline_units` | Tools | Outline units | Points | 是 |
| `units` | Tools | Measurement units | Millimetres | 是 |
| `default_dpi` | Documents | Default resolution | 300 dpi | 是 |
| `show_scrollbars` | Documents | Scrollbars | On | 是 |
| `duplicate_offset_mm` | Documents | Duplicate offset | 0 mm | 是 |
| `assistant_presets` | Assistant | Assistant presets | None saved | 否 |
| `plugins` | Plugins | Installed plugins | None installed | 否 |
| `shortcuts` | Shortcuts | Command shortcuts | Built-in shortcuts | 是 |
| `node_shortcuts` | Shortcuts | Node editing shortcuts | Built-in shortcuts | 是 |
| `text_shortcuts` | Shortcuts | Text editing shortcuts | Built-in shortcuts | 是 |
| `effect_shortcuts` | Shortcuts | Effect shortcuts | Built-in shortcuts | 是 |

默认值描述与 `settings.rs` 的实际默认保持一致（例如 `nudge_mm` 为 2.54、
`super_nudge_mm` 约 5.08、`default_dpi` 为 300、`similar_tolerance` 为 10）。
标签中的中文片段仅用于演示搜索的中文精确子串匹配，正式界面文案仍由语言包提供。

## 选择联动

- `SettingsNav::new()` 默认选中第一个分类（General）。
- `selected_category()` 返回当前分类。
- `select(category)` 只改变选中分类，不触碰目录、条目列表或任何搜索结果。
- `items_in(category)` 按卡片顺序返回该分类的条目 id 列表。
- `locate(item)` 返回 `(分类, 该分类内的序号)`，序号与 `items_in` 的顺序一致，
  用于搜索后跳转到具体分类和行；未知条目返回 `None`。

## 搜索与高亮规则

`search(query) -> Result<SettingsSearch, SettingsError>` 遍历全部条目，按标签与
稳定键匹配：

- 纯 ASCII 查询按 ASCII 不区分大小写匹配（例如 `LANGUAGE` 与 `language` 等价）。
- 含任意非 ASCII 字符的查询按精确子串匹配（中文按原样子串匹配，例如 `界面`）。
- 结果按分类顺序分组，组内保持卡片顺序；每个命中给出条目 id 与标签内首个匹配的
  字节区间 `highlight`，供界面高亮；若仅命中键而无标签命中，则 `highlight` 为 `None`。
- 空白查询（去掉空白后为空）返回空搜索；无命中同样返回空搜索（`is_empty()` 为真）。
- 搜索不改变当前选中分类。
- 查询上限为 `MAX_QUERY_CHARS`（64）个字符（按字符计，一个汉字算一个）；超长返回
  `QueryTooLong`。含控制字符的查询返回 `ControlCharacter`（控制字符判定先于空白与
  长度判定，因此含制表符或换行的查询被拒绝而不是当作空白）。

## 单项重置规则

`reset_target(item) -> Result<ResetTarget, SettingsError>` 对目录内条目返回：

- `item`：被重置的条目；
- `category`：所属分类；
- `description`：有界的默认值描述（取自条目的 `default_value`）；
- `resettable`：是否应用重置，用户数据条目为 `false`。

重置只恢复该条目一个默认值，宿主负责写入并持久化，不影响其他条目。未知条目被
拒绝为 `UnknownItem`。

## 窄窗布局阈值

`layout(width_px) -> SettingsLayout`：

- 宽度严格小于 `STACK_BELOW_PX`（760 像素）：`Stacked`，分类导航堆叠在内容卡片之上。
- 宽度大于等于 760（阈值取闭区间）：`Split`，导航与卡片左右并排。

## 有界与查询限制

| 常量 | 值 | 含义 |
|---|---|---|
| `MAX_ITEMS` | 64 | 目录条目上限；`all_items().len()` 不超过该值 |
| `MAX_QUERY_CHARS` | 64 | 搜索查询字符上限，超出即 `QueryTooLong` |
| `STACK_BELOW_PX` | 760 | 小于该宽度时导航堆叠 |

另有内部常量 `MAX_LABEL_CHARS`（80）用于约束标签长度（由测试保证）。

## 接口

| 项 | 说明 |
|---|---|
| `SettingsCategory` | 分类枚举：`General`、`Appearance`、`Tools`、`Documents`、`Assistant`、`Plugins`、`Shortcuts`；`ALL`、`id()`、`parse(&str)`、`label()`、`i18n_key()` |
| `SettingsItemId` | 稳定条目标识，包裹设置键；`as_str()` |
| `SettingsItem` | 目录条目：`id`、`category`、`label`、`label_i18n`、`default_value`、`resettable` |
| `all_items()` | 返回全部条目（`&'static [SettingsItem]`） |
| `SettingsNav` | 导航模型：`new()`、`selected_category()`、`select()`、`items_in()`、`search()`、`locate()`、`reset_target()`；`Default` |
| `SettingsSearch` | 搜索结果：`groups()`、`is_empty()`、`matched_count()` |
| `SearchGroup` | 一个分类的命中组：`category()`、`matches()` |
| `SearchMatch` | 单个命中：`item()`、`highlight() -> Option<Range<usize>>` |
| `ResetTarget` | 重置元数据：`item`、`category`、`description`、`resettable` |
| `SettingsLayout` | `Split`、`Stacked` |
| `layout(u32)` | 按宽度返回布局 |
| `SettingsError` | 错误枚举：`code()`、英文 `Display`、`std::error::Error` |

## 错误码

`SettingsError` 每个变体都有唯一的稳定 snake_case 短码、固定英文说明，并实现
`std::error::Error`。错误信息不携带任何输入片段。

| 变体 | `code()` | 说明 |
|---|---|---|
| `QueryTooLong` | `query_too_long` | 查询超过 `MAX_QUERY_CHARS` |
| `ControlCharacter` | `control_character` | 查询含控制字符 |
| `UnknownItem` | `unknown_item` | 条目不在目录中 |

## 测试

`settings_nav::tests` 共 17 项，全部纯逻辑，不联网、不读时钟、不访问文件。

| 测试 | 覆盖点 |
|---|---|
| `category_ids_are_unique_and_round_trip` | 分类 id 非空、ASCII、snake_case、唯一、`parse` 往返；未知与空串返回 `None`；标签与语言键非空 |
| `every_item_maps_to_a_known_category_with_unique_keys` | 条目数不超过 `MAX_ITEMS`；分类合法；键唯一；标签在界内；语言键与默认值非空；每个分类至少一个条目 |
| `default_selection_is_the_first_category` | 默认选中第一个分类 General |
| `select_changes_only_the_selection` | 选中只改变选区，条目列表不变 |
| `items_in_preserve_the_catalogue_order` | 条目前后顺序正确、数量与目录一致、分类匹配 |
| `search_is_ascii_case_insensitive_with_highlight` | ASCII 不区分大小写匹配，高亮字节区间正确且与大小写无关 |
| `search_matches_chinese_exactly` | 中文整词与子串精确匹配、高亮区间正确、不存在的中文查询为空 |
| `search_groups_follow_category_order` | 命中组按分类顺序排列，跨多个分类 |
| `blank_query_returns_an_empty_search` | 空白查询返回空搜索；含控制字符的空白被拒绝 |
| `no_result_query_returns_an_empty_search` | 无命中返回空搜索、计数为 0 |
| `query_bounds_and_control_characters_are_refused` | 边界长度允许、超一即 `QueryTooLong`；制表/换行/响铃为 `ControlCharacter` |
| `search_does_not_change_the_selection` | 搜索（含跨分类、无结果）不改变选中 |
| `locate_returns_the_category_and_index` | 命中条目定位到正确分类与序号；首项为 0；未知为 `None` |
| `reset_target_for_known_and_unknown_items` | 已知条目返回分类与默认描述；用户数据条目 `resettable=false`；未知条目 `UnknownItem` |
| `layout_threshold_boundaries` | 阈值下为 `Stacked`、阈值为 `Split`（闭区间），端点正确 |
| `error_codes_are_unique_and_displayed` | 三个错误短码唯一、非空、snake_case；`Display` 非空；实现 `std::error::Error` |
| `extreme_inputs_do_not_panic` | 超长查询被拒绝、多字节与 emoji 查询不 panic、空查询为空、空字符被拒绝 |

## 接入方式（后续 PR）

本次只做纯逻辑，尚未接入设置面板界面。后续 PR 将：

- 在 `apps/tracedraw/src/ui/options.rs`（或新的设置面板文件）用 `SettingsCategory::ALL`
  渲染左侧分类、用 `items_in` 渲染右侧卡片，按 `selected_category()` 与 `select()`
  联动；
- 用 `search` 的 `groups()`、`matches()`、`highlight()` 渲染搜索结果并跳到
  `locate()` 给出的分类与行；
- 用 `reset_target()` 为每个条目提供单项重置按钮，宿主调用现有设置保存流程持久化；
- 按 `layout(ui.available_width() as u32)` 在窄窗切换堆叠/并排；
- 补齐 24 种语言包与截图，并把 `settings.category.*`、`settings.*.*` 各键登记到
  i18n 表。`settings.rs` 与 `ui/theme.rs` 本次不改。

云端可运行以下命令验证：

```sh
cargo test -p tracedraw --lib settings_nav
cargo clippy --workspace --tests
cargo build -p tracedraw
```

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustfmt`、`clippy`、`rustc`），因此：

- 已完成：对照 `apps/tracedraw/src/settings.rs` 的真实字段名与 `Default` 默认值逐项
  核对目录中的键与默认描述（如 `nudge_mm`、`super_nudge_mm`、`default_dpi`、
  `similar_tolerance`、`macro`/`crop` 等布尔默认）；对照 `lib.rs` 模块列表风格把
  `mod settings_nav;` 放在 `mod settings;` 之后；按编译器视角检查了所有权、借用、
  类型与全部测试断言；确认非测试代码没有 `unwrap`、`expect`、`panic!`、`todo!`、
  `unimplemented!`，没有 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、
  `Instant`，没有对用户/文件数据的裸索引，没有新增依赖，代码与注释为英文且无 em dash。
- 未验证：真实编译与 `cargo test` 运行结果、`cargo clippy --tests` 告警、`rustfmt`
  格式检查、wasm32 构建；这些需由云端 CI 运行上面的命令确认，以 CI 为准。

## 可回退方法

删除 `apps/tracedraw/src/settings_nav.rs` 与 `docs/fangcun/e92-settings-nav.md`，
并移除 `apps/tracedraw/src/lib.rs` 中的 `mod settings_nav;` 一行即可。该模块自包含，
没有其他模块引用，回退不影响设置、主题或其他功能。
