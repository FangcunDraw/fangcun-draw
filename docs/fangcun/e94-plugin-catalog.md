# E94 离线插件目录卡片网格（Issue #311）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e94-plugin-catalog`
- 实现：`apps/tracedraw/src/plugin_catalog.rs`（纯逻辑，不依赖界面、网络、时钟、线程或文件系统）
- 规格来源：Issue #311「离线插件目录卡片网格」与任务书

## 范围与边界

为插件目录的卡片网格提供离线、有界的纯逻辑数据模型：每张卡片有图标键、
短描述、分类标签和安装按钮状态；顶部有一个分类筛选，与搜索文本组合
（AND）；提供无结果空状态标志、窄屏单列阈值，以及按分类统计的计数。

模块只做校验、筛选、排序、计数、按钮状态和布局判定，**不做界面渲染**、
**不联网**、**不读写文件**、**不读时钟、不起线程**，因此可在
`wasm32-unknown-unknown` 上编译运行。真正的安装不在本模块发生：用户点击
安装按钮后，由宿主走既有的插件安装流程（`assistant::plugin_install`），
本模块只报告按钮状态。插件标识用
`assistant::plugin_manifest::valid_name` 校验，保证卡片与已安装插件的命名
规则一致。

本次不改 `ui/` 面板，不新增 24 个语言包键，也不产出截图：卡片网格界面、
语言键与截图放到后续 PR。只允许改动三个文件：本模块、`lib.rs` 增加一行
`mod plugin_catalog;`、本说明文档。

## 接口

| 项 | 说明 |
|---|---|
| `MAX_ENTRIES` | 目录最多条目数，`512` |
| `MAX_NAME_CHARS` | 条目显示名上限（字符），`64` |
| `MAX_DESCRIPTION_CHARS` | 条目短描述上限（字符），`160` |
| `MAX_TAGS` | 单条目标签数上限，`8` |
| `MAX_TAG_CHARS` | 单个标签字符上限，`24` |
| `MAX_ICON_CHARS` | 图标键字符上限，`32` |
| `MAX_QUERY_CHARS` | 搜索词字符上限，`64` |
| `SINGLE_COLUMN_BELOW_PX` | 低于该宽度（像素）用单列，`480` |
| `CatalogCategory` | 分类：`Layout`、`Export`、`Qr`、`Text`、`Imaging`、`Utilities`；`ALL`、`id()`、`parse(&str)`、`label()`、`i18n_key()`、`order()` |
| `InstallState` | 安装状态：`NotInstalled`、`Installed`、`UpdateAvailable`；`ALL`、`code()`、`parse(&str)` |
| `InstallButton` | 按钮：`Installable`、`Installed`、`Update`；`from_state()`、`code()`、`label()`、`i18n_key()` |
| `CatalogLayout` | 网格形态：`Grid`、`SingleColumn`；`is_single_column()` |
| `CatalogEntry` | 一张卡片：`id`、`name`、`description`、`category`、`tags`、`icon`、`install` |
| `CatalogEntry::new(id, name, description, category, tags, icon, install)` | 校验并生成条目，失败返回 `CatalogError`，不截断 |
| `CatalogEntry` 访问器 | `id()`、`name()`、`description()`、`category()`、`tags()`、`icon()`、`install_state()` |
| `CatalogView` | 筛选结果：`entries()`、`is_empty()`、`len()` |
| `PluginCatalog` | 目录本体：`build(Vec<CatalogEntry>)`、`entries()`、`is_empty()`、`len()`、`search_and_filter(query, category)`、`counts_by_category()`、`install_state(id)`、`button_state(id)`、`layout(width_px)` |
| `CatalogError` | 拒绝原因，带稳定短码 `code()` 与英文 `Display` |

```rust
use crate::plugin_catalog::{
    CatalogCategory, CatalogEntry, InstallState, PluginCatalog,
};

let entries = vec![
    CatalogEntry::new(
        "contour-tool",
        "Contour Tool",
        "trace edges of a bitmap",
        CatalogCategory::Imaging,
        vec!["trace".to_string()],
        "imaging.contour",
        InstallState::NotInstalled,
    )?,
    CatalogEntry::new(
        "qr-grid",
        "QR Grid",
        "lay out QR codes on a page",
        CatalogCategory::Qr,
        vec!["qr".to_string()],
        "qr.grid",
        InstallState::UpdateAvailable,
    )?,
];
let catalog = PluginCatalog::build(entries)?;

// 顶部筛选：分类 + 搜索（AND），空白搜索返回该分类全部。
let view = catalog.search_and_filter("qr", Some(CatalogCategory::Qr))?;
for card in view.entries() {
    let _button = catalog.button_state(card.id());
}

// 窄屏阈值的单列 / 网格判定。
let layout = PluginCatalog::layout(360);
```

## 规则

### 条目字段与边界

| 字段 | 规则 |
|---|---|
| `id` | 必须通过 `plugin_manifest::valid_name`：首字符小写字母，其后为小写字母、数字、`-`、`_`，长度 1 到 64 字节；否则 `InvalidId` |
| `name` | 非空、不超过 `MAX_NAME_CHARS` 字符、无控制字符；否则 `InvalidName` |
| `description` | 非空、不超过 `MAX_DESCRIPTION_CHARS` 字符、无控制字符；否则 `InvalidDescription` |
| `category` | `CatalogCategory` 之一，枚举保证 |
| `tags` | 数量不超过 `MAX_TAGS`；每个非空、不超过 `MAX_TAG_CHARS` 字符、无控制字符；超量返回 `TooManyTags`，单个非法返回 `InvalidTag` |
| `icon` | 非空、纯 ASCII、不超过 `MAX_ICON_CHARS` 字符、无控制字符；否则 `InvalidIcon` |
| `install` | `InstallState` 之一，枚举保证 |

被拒绝的条目不入目录，错误信息为固定英文，不拼接待拒原串。

### 筛选、搜索与组合

- 搜索词超过 `MAX_QUERY_CHARS` 字符返回 `QueryTooLong`；含控制字符返回
  `QueryHasControl`；任何输入都不 panic。
- 搜索词先 `trim`，再做 ASCII 大小写无关的匹配：在名称、短描述、标签任一
  字段上做子串匹配。中文字符保持原样，即精确子串匹配（不做大小写或归一化）。
- 分类与搜索用 AND 组合：只保留同时满足「分类等于所选分类」和「命中搜索词」
  的条目；分类为 `None` 时不限分类。
- 空白搜索（空串或纯空白）返回所选分类下的全部条目（分类为 `None` 时返回全部）。

### 排序

结果按固定顺序排列，保证跨帧稳定：先按分类在 `CatalogCategory::ALL` 中的
顺序，其次按名称（字节序），最后按 `id`（字节序）。

### 安装按钮状态

由条目的 `InstallState` 映射得到按钮：

| `InstallState` | 短码 | 按钮 | 按钮短码 |
|---|---|---|---|
| `NotInstalled` | `not_installed` | `Installable` | `installable` |
| `Installed` | `installed` | `Installed` | `installed` |
| `UpdateAvailable` | `update_available` | `Update` | `update` |

`install_state(id)` 与 `button_state(id)` 对未知 `id` 返回 `None`。安装动作由
宿主通过既有插件安装流程执行，本模块无网络、不执行安装。

### 布局阈值

`layout(width_px)`：`width_px < SINGLE_COLUMN_BELOW_PX` 时返回
`SingleColumn`，否则返回 `Grid`。边界确定：恰好等于 `480` 时为 `Grid`，
`479` 及以下为 `SingleColumn`。

## 错误码

`CatalogError` 共 10 个稳定短码，各自唯一，`Display` 为固定英文：

| 变体 | `code()` | 说明 |
|---|---|---|
| `InvalidId` | `invalid_id` | 插件标识非法 |
| `InvalidName` | `invalid_name` | 显示名非法 |
| `InvalidDescription` | `invalid_description` | 短描述非法 |
| `InvalidTag` | `invalid_tag` | 单个标签非法 |
| `TooManyTags` | `too_many_tags` | 标签数量超限 |
| `InvalidIcon` | `invalid_icon` | 图标键非法 |
| `TooManyEntries` | `too_many_entries` | 条目数量超限 |
| `DuplicateId` | `duplicate_id` | 标识重复 |
| `QueryTooLong` | `query_too_long` | 搜索词超长 |
| `QueryHasControl` | `query_has_control` | 搜索词含控制字符 |

## 测试

`crate::plugin_catalog::tests` 共 15 项，全部为内存纯逻辑测试，不联网、不读
时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `category_ids_round_trip` | 6 个分类的 `id()`/`parse()` 往返、`order()` 递增、`label()`/`i18n_key()` 非空 |
| `entry_validation_rejects_bad_fields` | 非法 id、空名称、超长描述、超量标签、非法标签、空图标各返回对应短码；正常条目通过 |
| `duplicate_id_is_refused` | 重复标识构建返回 `duplicate_id` |
| `entry_bound_is_refused` | `MAX_ENTRIES + 1` 条返回 `too_many_entries` |
| `filter_by_category_only` | 仅按分类筛选，顺序稳定，空分类返回空视图 |
| `search_matches_ascii_case_chinese_and_tags` | ASCII 大小写无关、中文精确子串、按标签匹配 |
| `combined_search_and_category` | 搜索与分类 AND 组合，命中与未命中 |
| `results_are_in_deterministic_order` | 分类顺序优先，其次名称，其次 id |
| `empty_state_when_nothing_matches` | 无结果时 `is_empty`/`len == 0` |
| `counts_by_category_reports_all` | 各分类计数，含 0 的分类 |
| `install_state_and_button_state` | 状态与按钮映射、未知 id 返回 `None` |
| `query_bounds_and_control_chars_refused` | 超长/控制字符拒绝，空白搜索返回全部 |
| `layout_threshold_is_deterministic` | `480` 边界、`0` 与两端极值 |
| `error_codes_are_unique_and_display` | 10 个短码唯一非空、`Display` 正确、实现 `std::error::Error` |
| `extreme_input_does_not_panic` | 超长/超量/控制输入只返回错误不 panic，布局极值确定 |

## 接入方式

`apps/tracedraw/src/lib.rs` 在模块列表中按字母顺序新增一行：

```rust
mod plugin_catalog;
```

后续 PR 的卡片网格界面按以下方式使用本模块：

- 用 `PluginCatalog::build` 装载离线目录数据（来自内置清单，有界
  `MAX_ENTRIES`），用 `search_and_filter` 结合顶部分类筛选与搜索框得到
  `CatalogView`。
- `CatalogView::is_empty` 为真时显示空状态文案。
- 用 `button_state(id)` 决定每张卡片安装/已安装/更新按钮，点击安装时调用
  既有 `assistant::plugin_install` 流程。
- 用 `PluginCatalog::layout(width)` 在窄宽度切换单列。
- `counts_by_category()` 用于分类标签上的计数。
- 文案通过 i18n 表（`docs/i18n.md`），本模块已给出 `i18n_key()`（分类与按钮），
  24 个语言键在后续 PR 补齐并附截图；本 PR 不新增语言包键、不出截图、不改
  `ui/` 面板。

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustfmt`、`clippy`、`rustc`），因此：

- 已完成：对照 `apps/tracedraw/src/assistant/plugin_manifest.rs` 复核
  `valid_name` 与 `MAX_NAME_LEN`（首字符小写字母、其后小写字母/数字/`-`/`_`、
  1 到 64 字节）；逐段按编译器视角检查所有权、借用（如 `build` 用块作用域
  结束对 `entries` 的借用后再移动）、类型与测试断言；确认非测试代码没有
  `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，没有对用户/文件数据
  的裸索引，没有 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、
  `Instant`、网络或线程调用，没有新增依赖，没有 em dash，未改动 `ui/` 与其他
  模块。
- 未验证：真实编译与 `cargo test` 运行、`cargo clippy --tests` 告警、
  `rustfmt`、wasm32 构建；以云端 CI 为准运行以下命令确认：

```sh
cargo test -p tracedraw --lib plugin_catalog
cargo clippy --workspace --tests
cargo build -p tracedraw
```

## 可回退方法

删除 `apps/tracedraw/src/plugin_catalog.rs`、`docs/fangcun/e94-plugin-catalog.md`，
并移除 `apps/tracedraw/src/lib.rs` 中的 `mod plugin_catalog;` 一行即可。该模块
自包含，没有其他模块引用，也没有界面或语言包改动，回退不影响插件清单、安装、
审计或其他功能。
