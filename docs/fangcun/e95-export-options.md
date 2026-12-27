# E95 导出/打印对话框选项模型（Issue #312）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e95-export-options`
- 实现：`apps/tracedraw/src/export_options.rs`（纯逻辑，不依赖界面、文件系统、时钟、线程或网络，wasm32 安全）
- 规格来源：Issue #312「导出/打印对话框重做」与任务书

## 范围与边界

本模块只承载导出与打印对话框在生成文件之前的“选项模型”：输出格式、页范围、分辨率、出血、
颜色空间、出血标记与拼合，以及它们之间的组合约束、校验摘要与“是否可直接付印”的判定。

- 纯逻辑：不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、网络或线程。
- 非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不对用户或文件数据做裸索引。
- 不改动现有导出代码，不写文件，不出界面文案，不新增语言包键。后续 PR 才接入对话框与截图。
- 采用 `#![allow(dead_code)]`，因为在界面接入之前部分公开能力仅供测试与后续调用。

## 选项与默认值

`ExportOptions` 是对话框持有的“原始选择”，字段公开，可以暂时持有越界值；`validate` 负责拒绝。

| 字段 | 类型 | 默认值 | 说明 |
|---|---|---|---|
| `format` | `ExportFormat` | `Pdf` | 输出格式 |
| `range` | `PageRange` | `All` | 页范围 |
| `dpi` | `u32` | `300`（`PRINT_MIN_DPI`） | 分辨率 |
| `bleed_mm` | `f32` | `0.0` | 出血，毫米，0 表示无出血 |
| `colour_space` | `ColourSpace` | `Rgb` | 颜色空间 |
| `include_bleed_marks` | `bool` | `false` | 是否绘制出血标记 |
| `flatten` | `bool` | `false` | 是否拼合为单一图层 |

`ExportOptions::default()` 给出上表默认值，默认值本身可通过 `validate` 校验（但默认 `print_ready` 为假）。
`ExportOptions::for_format(format)` 以指定格式加默认其余字段构造，便于下拉框切换格式。

## 有界常量

| 常量 | 值 | 说明 |
|---|---|---|
| `MIN_DPI` | `36` | 分辨率下限 |
| `MAX_DPI` | `2400` | 分辨率上限 |
| `MAX_BLEED_MM` | `20.0` | 出血上限（毫米） |
| `MAX_PAGES` | `1000` | 页数上限，同时是有效页列表的长度上限 |
| `PRINT_MIN_DPI` | `300` | 付印建议分辨率，低于它给出警告且不算 print ready |
| `MAX_SUMMARY_CHARS` | `240` | 摘要字符上限 |
| `MAX_WARNINGS` | `8` | 警告条数上限 |
| `MAX_WARNING_CHARS` | `160` | 单条警告字符上限 |

## 每个格式的能力

`ExportFormat` 取值为 `Pdf`、`Svg`、`Png`、`Tiff`、`Cdr`，各带稳定 `id()`：
`pdf`、`svg`、`png`、`tiff`、`cdr`。`capabilities()` 返回 `FormatCapabilities`，四个独立标志：

| 格式 | `id()` | 矢量 `vector` | 栅格 `raster` | 出血 `bleed` | 分辨率 `dpi` | 支持的颜色空间 |
|---|---|---|---|---|---|---|
| `Pdf` | `pdf` | 是 | 是 | 是 | 是 | RGB、CMYK、Gray |
| `Svg` | `svg` | 是 | 否 | 否 | 否 | RGB、Gray |
| `Png` | `png` | 否 | 是 | 否 | 是 | RGB、Gray |
| `Tiff` | `tiff` | 否 | 是 | 是 | 是 | RGB、CMYK、Gray |
| `Cdr` | `cdr` | 是 | 是 | 是 | 是 | RGB、CMYK、Gray |

辅助方法：`supports_dpi()`、`supports_bleed()`、`default_dpi()`（支持分辨率时为 `Some(300)`，否则 `None`）、
`supported_colour_spaces()`、`supports_colour(cs)`。`label()` 给出短标签（`PDF`、`SVG` 等）。

## 页范围

`PageRange` 是一基页号，取值为 `All`、`Current`、`Single`、`Range`：

- `All`：全部页。
- `Current(usize)`：对话框里当前页，携带其一基页号，便于仅凭页数完成校验。
- `Single(usize)`：指定单页。
- `Range { start, end }`：闭区间页段。

校验规则（对页数 `page_count`）：`page_count` 必须落于 `1..=MAX_PAGES`；`Current`、`Single` 的页号必须
`1..=page_count`；`Range` 必须 `start >= 1`、`start <= end`、`end <= page_count`，否则 `RangeOutOfBounds`。
通过校验后，`effective_pages()` 返回升序的一基页号列表，长度不超过 `MAX_PAGES`。

## 颜色空间

`ColourSpace` 取值为 `Rgb`、`Cmyk`、`Gray`，各带稳定 `code()`：`rgb`、`cmyk`、`gray`；
`channels()` 分别返回 `3`、`4`、`1`；`label()` 返回 `RGB`、`CMYK`、`Gray`。
颜色空间必须被所选格式支持，否则 `ColourSpaceUnsupported`（例如 `Png`、`Svg` 上的 CMYK）。

## 校验流程与错误码

`ExportOptions::validate(page_count) -> Result<ValidatedExport, ExportError>` 按固定顺序检查，保证拒绝结果确定：

1. 无页（`page_count == 0`）或页数超过 `MAX_PAGES`；
2. 页范围与页数；
3. 分辨率对 `MIN_DPI`、`MAX_DPI`；
4. 出血对 `MAX_BLEED_MM`，且须有限、非负；
5. 颜色空间对格式；
6. 无出血能力的格式上要求正出血；
7. 无出血能力的格式上要求出血标记；
8. 纯矢量格式上要求拼合。

`ExportError` 的稳定短码与英文 `Display`（固定文本，不回显任何输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `NoPages` | `no_pages` | `the document has no pages` |
| `TooManyPages` | `too_many_pages` | `the document has too many pages to export` |
| `RangeOutOfBounds` | `range_out_of_bounds` | `the page range is outside the document` |
| `DpiOutOfBounds` | `dpi_out_of_bounds` | `the resolution is out of bounds` |
| `BleedOutOfBounds` | `bleed_out_of_bounds` | `the bleed is out of bounds` |
| `ColourSpaceUnsupported` | `colour_space_unsupported` | `the colour space is not supported by the format` |
| `BleedUnsupported` | `bleed_unsupported` | `the format does not support a bleed` |
| `BleedMarksUnsupported` | `bleed_marks_unsupported` | `the format does not support bleed marks` |
| `FlattenUnsupported` | `flatten_unsupported` | `the format does not support flattening` |

`ExportError` 实现 `Display` 与 `std::error::Error`，短码唯一，`ExportError::ALL` 列出全部变体。

## 校验结果与打印就绪

`ValidatedExport` 携带：`format()`、`effective_pages()`、`page_count()`、`dpi()`、`bleed_mm()`、
`colour_space()`、`include_bleed_marks()`、`flatten()`、`summary()`、`warnings()`、`print_ready()`。

- 摘要：英文，形如 `pdf: pages 2-4 (3 selected), 600 dpi, cmyk, bleed 3.0 mm, flatten off`；
  对不适用分辨率的格式显示 `resolution not applicable`，对无出血能力的格式显示 `no bleed`；
  整体按字符边界截到 `MAX_SUMMARY_CHARS`。
- 警告：固定顺序、英文、逐条截到 `MAX_WARNING_CHARS`，最多 `MAX_WARNINGS` 条，例如“分辨率低于付印下限”、
  “打印格式无出血”、“设置了出血标记但无出血”、“打印格式常用 CMYK”、“该格式不支持出血或打印标记”。
  警告只作提示，不阻断导出。
- `print_ready()`：当格式支持出血、`bleed_mm > 0`、颜色空间为 `Cmyk`、且 `dpi >= PRINT_MIN_DPI` 时为真。

## 接口

| 项 | 说明 |
|---|---|
| `ExportFormat` | `Pdf`、`Svg`、`Png`、`Tiff`、`Cdr`；`ALL`、`id`、`label`、`capabilities`、`supports_dpi`、`supports_bleed`、`default_dpi`、`supported_colour_spaces`、`supports_colour` |
| `FormatCapabilities` | `vector`、`raster`、`bleed`、`dpi` 四个 bool |
| `PageRange` | `All`、`Current`、`Single`、`Range` |
| `ColourSpace` | `Rgb`、`Cmyk`、`Gray`；`code`、`channels`、`label` |
| `ExportOptions` | 七个字段；`default`、`for_format`、`validate` |
| `ValidatedExport` | 校验结果与全部访问器；`print_ready` |
| `ExportError` | 九种拒绝；`ALL`、`code`、英文 `Display`、`std::error::Error` |

## 测试

`export_options::tests` 共 24 项，全部纯逻辑，不联网、不读时钟、不访问文件。覆盖：

- 默认值可用且默认非 print ready；`for_format` 保留默认。
- 格式 id、标签与逐格式能力（矢量/栅格/出血/分辨率），`default_dpi`。
- 页范围 `All`/`Current`/`Single`/`Range` 的有效页列表；越界页段与反向页段被拒。
- 分辨率上下界；矢量格式下分辨率在摘要中不适用。
- 出血上下界（含负值、超限、`NaN`、`Infinity`）。
- 无出血能力格式上正出血、出血标记被拒。
- 颜色空间短码与通道数；格式不支持的颜色空间被拒。
- 纯矢量格式拼合被拒。
- 摘要与警告有界、可读、条数受限。
- 有效页列表受 `MAX_PAGES` 约束；零页与超页数被拒。
- print ready 的正反用例（CMYK、出血、分辨率、格式）。
- 多重违规时按固定顺序报告首个错误。
- 错误短码唯一非空；`Display` 与作为 `std::error::Error` 可用。
- 极端输入（`usize::MAX`、`u32::MAX`、`f32::MAX`、`f32::NAN` 等）不 panic。

## 集成计划

后续 PR 在 `ui/dialogs.rs`（导出/打印对话框）中实例化 `ExportOptions`：格式下拉框按 `ExportFormat::ALL`
与 `label()` 展示并用能力标志禁用不适用的控件；分辨率、出血随格式起停；点击“导出”先调用 `validate`，
失败时用 `ExportError::code` 取文案键、`print_ready` 决定是否给出付印提示、`summary` 与 `warnings`
只作只读展示。界面文案统一走 `docs/i18n.md` 的 i18n 表，本模块不硬编码界面字符串。

## CI 说明

本机无 Rust 工具链，未运行 `cargo`。云端 CI 使用固定工具链 `1.97.0`，`clippy` 对库 crate 以 `-D warnings` 运行；
本模块为纯逻辑，`edition` 为 `2021`，不含也已规避的常见告警（手动区间比较改用 `(a..=b).contains`）。
提交前建议在具备工具链的环境运行：

```sh
cargo test -p tracedraw --lib export_options
cargo clippy -p tracedraw --lib
```

## 回退

撤销本 PR 的合并提交即可。本变更只新增一个纯逻辑模块、一行 `mod export_options;` 声明与本文档，
不涉及配置迁移、数据格式或导出路径，回退无副作用。
