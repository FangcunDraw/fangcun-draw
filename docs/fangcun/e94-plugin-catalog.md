# E94 离线插件目录卡片网格（Issue #311）

## 使用方式

从「工具」进入「插件」中的插件管理器，切换到「离线目录」。卡片显示图标、名称、版本、分类、简介、所需权限和安装状态。可按绘图、图层或画布筛选，并同时搜索名称、版本、本地化分类、简介或权限。没有匹配项时会提示更换条件。

目录沿用 `apps/tracedraw/src/plugins/catalog.json` 的实际分类、翻译和排列顺序。可用宽度不足 480 个界面点时排成单列，达到阈值后排成双列。结果区域可以独立滚动。「已安装」页保留原有宽度和管理入口。

浏览目录不会联网、执行脚本或写入偏好。点击「安装」后，管理器再次确认没有同名插件，随后将内置源码和预期名称传给 `App::install_plugin_source`。现有安装流程负责在空白文档中检查插件，成功后保存并更新状态。已安装的同名插件即使停用，也不能从卡片覆盖。可在「已安装」页管理它。

安装来源包括新建插件模板、`docs/behavior/plugins.md` 中的三个示例和[弦格选区出稿脚本](../../examples/plugins/xiange.js)。目录仅提供展示信息。名称及版本匹配内置脚本才能安装，未知条目不提供安装动作，损坏或重复的元数据会提示跳过。内置脚本与清单式插件包分开处理，不提供自动更新。

搜索「弦格」或「Xiange」后安装，也可用「安装插件」打开同一份 JS 文件，任选一种即可。在普通画布上选中可编辑的图形，进入「工具 → 插件 → 弦格 Xiange」。逐件单角线按每个对象处理，整组单角线按最外框处理，整组双角线另标出外扩 3 毫米的位置。1:1 校样会在整组单角线之外标出上方宽度和左侧高度。每次可一步撤销，原选区保留。线条是独立对象，原稿移动后需重新核对。导出时请包含新增对象，避免叠加打印标记。

## 模型接口

以下为 `apps/tracedraw/src/plugin_catalog.rs` 的通用清单模型。内置示例使用其布局、安装状态和输入上限。清单插件的标识、通用分类及排序规则独立于上面的脚本示例。

| 项 | 说明 |
|---|---|
| `MAX_ENTRIES` | 目录最多条目数，`512` |
| `MAX_NAME_CHARS` | 条目显示名上限（字符），`64` |
| `MAX_DESCRIPTION_CHARS` | 条目短描述上限（字符），`160` |
| `MAX_TAGS` | 单条目标签数上限，`8` |
| `MAX_TAG_CHARS` | 单个标签字符上限，`24` |
| `MAX_ICON_CHARS` | 图标键字符上限，`32` |
| `MAX_QUERY_CHARS` | 搜索词字符上限，`64` |
| `SINGLE_COLUMN_BELOW_PX` | 低于该宽度（界面点）用单列，`480` |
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

## 界面验证与回退

- `plugins::catalog::tests` 覆盖搜索、分类、多语言、元数据异常、悬浮提示、已安装状态和空结果。来源测试逐条对照模板、文档或独立脚本及版本。`plugins::xiange_tests` 另用无窗口编辑器核验安装、绘图与撤销。
- `ui_pr355_shots` 用离线样例检查 180、260、340 和 620 个界面点下的列数与边界，模拟点击安装及已安装按钮，检查发出的请求。测试在宿主保存之前结束，不写入真实插件。
- 用 `cargo test -p tracedraw --lib -- plugin_catalog::tests plugins::catalog::tests` 运行对应测试。设置 `FANGCUN_SHOTS` 为输出目录后运行 `ui_pr355_shots` 可生成 100% 和 150% 两档界面图。模拟点击不能替代真实安装和重启后的持久化验收。
- 回退此次目录接入提交即可恢复旧目录。不会删除插件管理器中已经安装的插件。
