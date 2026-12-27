# E56 停靠面板宽度规则（Issue #273）

- 日期：2026-12-27
- 基线：`origin/main` `de6d676`
- 分支：`feat/e56-panel-width`
- 实现：`apps/tracedraw/src/panel_width.rs`（纯逻辑，不依赖界面、网络、时钟、环境变量或文件系统）
- 规格来源：Issue #273「停靠面板宽度」与任务书

## 范围与边界

新增一个独立模块，集中存放停靠面板与左侧工具箱的宽度规则：每个面板的默认宽度、
最小与最大宽度、拖动时的夹取、窗口过窄时为画布保留最小宽度的收缩规则、
双击拖动柄回到默认值、按面板记住上次宽度，以及一套带版本号的严格导出与导入，
用于重启后恢复宽度且不超过窗口。

本次只加逻辑模块，不做界面，因此：

- 没有截图、没有 24 种语言包键，也没有改 `docs/features.md`、
  `DesignTasks-v1.1.csv` 或任何其他模块。
- 没有改共享入口 `ui/theme.rs`、`settings.rs`、`ui/dockers.rs`。
- 只改 3 个文件：新增 `apps/tracedraw/src/panel_width.rs`，
  在 `apps/tracedraw/src/lib.rs` 里加一行 `mod panel_width;`，
  新增本文档。本 PR 保持 Draft。
- 模块完全自包含，不引用其他模块的接口；只用标准库和已有的 `serde_json`。

模块不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、
网络或线程，浏览器（wasm32）构建可以直接使用。非测试代码没有 `unwrap`、
`expect`、`panic!`、`todo!`、`unimplemented!`，也没有对外部数据的裸索引。
代码与注释为英文，全文没有 em dash。

## 面板与宽度表

单位是界面点（point）。全局边界：`MIN_PANEL_WIDTH = 48`，
`MAX_PANEL_WIDTH = 720`，`DEFAULT_TOOLBOX_WIDTH = 72`，
`MIN_CANVAS_WIDTH = 240`，`MAX_PANELS = 9`，`MAX_EXPORT_BYTES = 4096`。

| 面板 | `PanelId` | `id()` | 默认 | 最小 | 最大 |
|---|---|---|---|---|---|
| 属性 | `Properties` | `properties` | 260 | 180 | 480 |
| 图层 | `Layers` | `layers` | 240 | 180 | 480 |
| 页面 | `Pages` | `pages` | 220 | 160 | 420 |
| 历史 | `History` | `history` | 240 | 160 | 420 |
| 颜色 | `Color` | `color` | 220 | 160 | 420 |
| 助手 | `Assistant` | `assistant` | 320 | 200 | 560 |
| AI 生成 | `AiGenerate` | `ai_generate` | 320 | 200 | 560 |
| 连接 | `Connections` | `connections` | 260 | 180 | 480 |
| 工具箱 | `Toolbox` | `toolbox` | 72 | 48 | 240 |

`PanelId::ALL` 的顺序就是上表顺序，窗口规则和导出文档都按这个顺序。
每个面板的最小、最大都落在全局边界之内。`id()` 是稳定的 snake_case 名称，
`parse(&str)` 精确匹配（区分大小写、不容忍首尾空格），不认识的名字返回 `None`。

## 规则

### 夹取（clamp）

`set(panel, requested, window_width)`：

1. `requested` 不是有限数（NaN、正负无穷）返回 `WidthError::NotFinite`；
   小于 0 返回 `WidthError::NegativeWidth`。被拒绝的请求什么都不记住。
2. 否则把 `requested` 夹到该面板自己的最小与最大之间，四舍五入到整点后记住。
3. 若夹取后的值等于该面板的默认值，则不记住，面板重新算作默认
   （`is_default` 为真，`len()` 不计它）。
4. 返回值是当前窗口下实际可用的宽度（见下面的窗口规则），
   记住的值不受窗口影响。

### 窗口规则

窗口宽度 `window_width` 至少为画布保留 `MIN_CANVAS_WIDTH` 点，
因此所有面板合计最多用 `window_width - MIN_CANVAS_WIDTH` 点（不小于 0）。

1. 先给每个面板它自己的最小值（如果它记住的值比最小值还小，就给记住的值）。
2. 如果这些最小值之和不超过预算：剩余部分按 `PanelId::ALL` 顺序分配，
   每个面板拿到「它想要的宽度减去已给的最小值」，直到剩余用完。
3. 如果窗口窄到连所有面板的最小值都放不下：按 `PanelId::ALL` 顺序依次分配，
   靠前的面板优先，后面的面板收缩到 0。

`window_width` 不是有限正数时按 0 处理。规则是确定的：不 panic，
不会产生负数或非有限宽度。900 点窗口的算例：预算 660，
属性 180、图层 180、页面 160、历史 140，其余为 0，画布 240。

记住的宽度不会被窗口规则改写：`fit(window_width)` 只给出当前窗口的视图，
`set` 只记住夹取后的值并返回窗口下可用的宽度。

### 双击复位

`reset(panel, window_width)` 是双击拖动柄的行为：清除该面板记住的宽度，
回到默认宽度，并返回当前窗口下可用的宽度（仍然受窗口规则约束）。
`reset_all(window_width)` 清除全部记住的宽度并返回整份窗口视图。

### 持久化

导出文档是一个 JSON 对象，只有两个字段，版本固定为 1：

```json
{"version":1,"panels":{"properties":260,"layers":240,"pages":220,"history":240,"color":220,"assistant":320,"ai_generate":320,"connections":260,"toolbox":72}}
```

- `panels` 按 `PanelId::ALL` 顺序写出全部 9 个面板，值是整点，
  因此导出再导入的结果完全一致（往返稳定）。
- 导入的检查顺序：
  1. 文本长度超过 `MAX_EXPORT_BYTES`（4096 字节）：`DocumentTooLarge`；
  2. 不是合法 JSON：`InvalidJson`；不是对象：`NotObject`；
  3. 出现 `version`、`panels` 之外的字段：`UnknownField`；
  4. 缺字段：`MissingField`；类型不对（例如 `version` 是字符串、
     `panels` 是数组、宽度是字符串或 null）：`WrongType`；
  5. `version` 不是 1：`UnsupportedVersion`；
  6. `panels` 里的条目超过 `MAX_PANELS`：`TooManyPanels`；
  7. 条目的键不是已知面板：`UnknownPanel`；
  8. 值不是有限数：`NotFinite`；值不在该面板自己的最小与最大之间：
     `ValueOutOfRange`（导入不夹取，越界一律拒绝）。
- 文档里没写的面板回到默认宽度；成功导入会整体替换记住的宽度。
- 失败的导入不会改动注册表：先全部校验，全部通过后才写入。

## 接口

| 项 | 说明 |
|---|---|
| `MIN_PANEL_WIDTH` / `MAX_PANEL_WIDTH` | 全局最小、最大宽度（点） |
| `DEFAULT_TOOLBOX_WIDTH` | 工具箱默认宽度（点） |
| `MIN_CANVAS_WIDTH` | 画布至少保留的宽度（点） |
| `MAX_PANELS` | `PanelId::ALL` 的面板数，也是导入条目数上限 |
| `MAX_EXPORT_BYTES` | 导入文档的字节上限 |
| `EXPORT_VERSION` | 导出与导入的版本，固定为 `1` |
| `PanelId` | 9 个面板；`ALL`、`id()`、`parse(&str)`、`default_width()`、`min_width()`、`max_width()`、`bounds()` |
| `WidthError` | 12 种拒绝原因；`ALL`、`code()`、英文 `Display`、`std::error::Error` |
| `PanelWidths` | 宽度注册表；`new()`、`width(panel)`、`remembered(panel)`、`set(panel, requested, window_width)`、`reset(panel, window_width)`、`reset_all(window_width)`、`is_default(panel)`、`len()`、`is_empty()`、`fit(window_width)`、`export_json()`、`import_json(&str)` |
| `PanelFit` | 某个窗口下的视图；`width(panel)`、`widths()`、`total()`、`canvas()`、`window()` |

```rust
use crate::panel_width::{PanelId, PanelWidths};

let mut widths = PanelWidths::new();

// 拖动把手时：记住夹取后的值，返回当前窗口下可用的宽度。
let shown = widths.set(PanelId::Properties, 333.4, window_width)?;

// 每一帧：按当前窗口取各面板的宽度，不改动记住的值。
let fit = widths.fit(window_width);

// 双击把手：回到默认宽度。
let shown = widths.reset(PanelId::Properties, window_width);

// 读写设置时。
let text = widths.export_json();
widths.import_json(&text)?;
```

## 错误码

错误信息是固定的英文句子，不回显任何输入内容。

| 短码 | 含义 |
|---|---|
| `not_finite` | 宽度不是有限数 |
| `negative_width` | 宽度小于 0 |
| `document_too_large` | 文档超过 `MAX_EXPORT_BYTES` |
| `invalid_json` | 文档不是合法 JSON |
| `not_object` | 文档不是 JSON 对象 |
| `missing_field` | 缺少必需字段 |
| `wrong_type` | 字段类型不对 |
| `unknown_field` | 出现版本 1 未定义的字段 |
| `unsupported_version` | 版本不是 1 |
| `too_many_panels` | 面板条目超过 `MAX_PANELS` |
| `unknown_panel` | 面板标识未知 |
| `value_out_of_range` | 宽度超出该面板的最小与最大 |

## 测试

`panel_width::tests` 共 19 项，纯内存，不联网、不读时钟、不访问文件。

| 测试 | 覆盖点 |
|---|---|
| `the_panel_table_is_consistent` | `ALL` 长度与 `MAX_PANELS` 一致、索引与顺序一致、标识唯一且能往返解析、默认落在最小与最大之间且为整点、工具箱默认等于 `DEFAULT_TOOLBOX_WIDTH` |
| `a_new_registry_holds_the_defaults_and_no_overrides` | 新注册表为空、每个面板是默认宽度、`Default` 与 `new()` 一致 |
| `a_request_below_the_minimum_lands_on_the_minimum` | 低于最小值被夹到最小值（含工具箱自己的较窄边界） |
| `a_request_above_the_maximum_lands_on_the_maximum` | 高于最大值被夹到最大值（含工具箱） |
| `a_narrow_window_shrinks_the_panels_and_keeps_the_canvas` | 窗口过窄时返回值被收缩、记住的值不变、合计不超过预算、画布不小于 `MIN_CANVAS_WIDTH` |
| `a_window_too_narrow_for_every_panel_shares_in_all_order` | 窗口窄到放不下所有最小值时按 `ALL` 顺序分配、后面的面板为 0、结果确定 |
| `a_wide_window_hands_the_leftover_out_in_all_order` | 预算够时先给最小值，剩余按 `ALL` 顺序分配到用完为止 |
| `set_refuses_a_nan_an_infinite_and_a_negative_request` | NaN、正负无穷、负数被拒绝，且什么都不记住 |
| `a_double_click_reset_goes_back_to_the_default` | 双击回到默认、`is_default` 为真、窄窗口下复位仍受窗口约束 |
| `reset_all_clears_every_override` | 全部回到默认、计数清零、返回的视图是默认宽度 |
| `the_override_count_follows_the_remembered_panels` | `len` / `is_empty` / `is_default` 跟随记住的面板；等于默认值的宽度不记住 |
| `fit_does_not_change_the_remembered_widths` | `fit` 不改动注册表 |
| `stored_widths_are_whole_points` | 记住的值四舍五入到整点；带小数的导入值同样取整，二次往返文档相同 |
| `export_and_import_round_trip_keeps_the_widths_and_the_defaults` | 导出再导入后各面板宽度、默认状态、计数与文档完全一致 |
| `an_import_of_a_subset_keeps_the_other_panels_at_their_defaults` | 只写部分面板的文档可用，未写的面板回到默认 |
| `a_strict_import_refusal_leaves_the_registry_untouched` | 未知字段、版本不符、未知面板、越界、非数值、非有限、缺字段、类型错误、非对象、非 JSON、超长文档全部被拒绝且注册表不变，各有对应错误 |
| `unknown_panel_ids_do_not_parse` | 空串、大小写不同、带空格、未知名称都不解析 |
| `the_error_codes_are_unique_and_the_messages_are_english` | 12 个短码唯一、非空、snake_case；`Display` 与 `std::error::Error` 文本非空且为 ASCII |
| `extreme_window_widths_never_panic_and_stay_finite` | 0、负数、极大值、无穷、NaN 的窗口宽度下 `fit` / `set` / `reset` / `reset_all` 都不 panic，宽度有限且不小于 0 |

## 接入计划（后续 PR）

本 PR 只加逻辑模块，以下内容留到之后的 PR：

1. 在 `ui/dockers.rs` 与工具箱的拖动柄上接入 `set` / `fit`，并画出拖动柄的高亮。
2. 拖动柄上显示左右调整的指针光标。
3. 在设置或菜单里加「重置面板宽度」，调用 `reset_all`。
4. 在 `settings.rs` 里用 `export_json` / `import_json` 读写宽度，
   启动时恢复，窗口变窄时用 `fit` 收缩而不改写记住的值。
5. 补 24 种语言包的界面键。
6. 补窄面板的截图与可视检查（`scripts/visual/`）。

云端可运行以下命令验证：

```sh
cargo test -p tracedraw --lib panel_width
cargo clippy --workspace --tests
cargo build -p tracedraw
```

## 本地验证结果与未验证项

本地环境没有 Rust 工具链（无 `cargo`、`rustc`、`rustfmt`、`clippy`），CI 才是权威：

- 已完成：按编译器视角逐段复核了类型、借用与所有权；结构体字面量字段齐全；
  局部变量没有遮蔽辅助函数名；临时值都绑定到了局部变量；只用了 1.97.0 可用的标准库接口；
  核对了 `serde_json` 在 `apps/tracedraw` 中的既有用法（与 `plugin_audit.rs` 相同的
  `Map` / `Value` 严格解析方式）；确认非测试代码没有 `unwrap`、`expect`、`panic!`、
  `todo!`、`unimplemented!` 或对外部数据的裸索引，没有 `std::fs`、时钟、环境或网络调用，
  没有新增依赖，没有 em dash，未改动其他模块。
- 未验证：真实编译与 `cargo test` 运行结果、`cargo clippy --tests` 告警、
  `rustfmt` 格式检查、wasm32 构建；需要云端 CI 运行上面的命令确认。

## 可回退方法

删除 `apps/tracedraw/src/panel_width.rs`、`docs/fangcun/e56-panel-width.md`，
并移除 `apps/tracedraw/src/lib.rs` 中的 `mod panel_width;` 一行即可。
该模块自包含，没有其他模块引用，也没有界面或语言包改动，回退不影响任何现有功能。
