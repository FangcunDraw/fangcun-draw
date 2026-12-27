# E53 面板统一组件规格（Issue #270）

- 日期：2026-12-27
- 基线：`origin/main` `ef251aa`
- 分支：`feat/e53-panel-components`
- 实现：`apps/tracedraw/src/panel_components.rs`（纯逻辑，不依赖界面、语言包、文件系统、环境变量、进程、时钟、线程或网络，wasm32 安全）
- 规格来源：Issue #270「面板统一组件规格」与任务书

## 范围与边界

各侧面板反复绘制同一组小部件：带可选标题栏的圆角卡片、可折叠区块、提示横幅、状态药丸和
可移除标签切片。本模块只承载这些部件背后的规则：尺寸数字、折叠状态、文本边界、合法取值校验
与换行估算。它不绘制任何界面、不含语言包字符串，因此桌面端与浏览器端共用同一套数字与限制，
并且可以在没有运行应用的情况下测试。

- 纯逻辑：不使用 `std::fs`、`std::env`、`std::process`、`SystemTime::now`、`Instant`、网络或线程。
- 非测试代码不使用 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也不对用户或文件数据做裸索引。
- 编辑范围恰好三个文件：本模块、`apps/tracedraw/src/lib.rs` 中新增的 `mod panel_components;`、本说明文档。
- 不修改 `ui/theme.rs`，不改动任何面板代码，不引入语言包。

## 组件与字段边界

`SectionCardSpec` 是卡片的可绘制数字，字段为普通取值，由 `validate()` 逐项对照公开的上下限常量：

| 字段 | 类型 | 含义 | 下界常量 | 上界常量 |
|---|---|---|---|---|
| `padding` | `u16` | 边框与内容之间的间距（点） | `PADDING_MIN` = 0 | `PADDING_MAX` = 48 |
| `radius` | `u16` | 圆角半径（像素） | `RADIUS_MIN` = 0 | `RADIUS_MAX` = 32 |
| `border` | `u16` | 边框宽度（像素），0 表示无边框 | `BORDER_MIN` = 0 | `BORDER_MAX` = 8 |
| `title_bar` | `bool` | 是否在内容上方绘制标题栏 | 无（布尔值恒合法） | 无 |

- `validate()` 返回 `Result<(), ComponentError>`，按 padding、radius、border 顺序检查，越界返回对应错误。
- `is_valid()` 是只读布尔快查，宿主可在 `validate()` 之前调用。
- `Default` 给出安全默认值：`padding=8`、`radius=6`、`border=1`、`title_bar=true`。

## 折叠状态与会话记忆

- `CollapsibleSection { collapsed: bool }`：`new()` 初始展开；`is_collapsed()`、`is_expanded()`、
  `set_collapsed(bool)`、`toggle()`。仅保存一个区块的开合状态。
- `CollapseMemory`：有界的内存映射，记录「命名的区块是否被折叠」，只在会话内存在，永不写入磁盘或文件。
  - 键先去首尾空白并按字符边界截到 `MAX_TEXT_CHARS`；空白键或含控制字符的键被拒绝（不存储）。
  - 最多保存 `MAX_REMEMBERED_SECTIONS`（64）个键；达到上限后新键不被存储，直到 `forget()` 释放槽位；
    已存在的键仍可更新。
  - `remember(key, bool) -> bool` 表示是否已存储或更新；`is_collapsed(key)` 未知键默认 `false`（展开）；
    `toggle(key) -> bool` 返回新的折叠状态（新键首次切换即折叠）；另有 `forget()`、`clear()`、`len()`、
    `is_empty()`、`capacity()`。

## 变体与状态

`BannerVariant`（提示横幅严重度）与 `PillStatus`（状态药丸状态）各带稳定 snake_case `code()`：

| 枚举 | 变体 | `code()` |
|---|---|---|
| `BannerVariant` | `Info` | `info` |
| `BannerVariant` | `Note` | `note` |
| `BannerVariant` | `Warning` | `warning` |
| `BannerVariant` | `Error` | `error` |
| `PillStatus` | `Ok` | `ok` |
| `PillStatus` | `Busy` | `busy` |
| `PillStatus` | `Warn` | `warn` |
| `PillStatus` | `Error` | `error` |
| `PillStatus` | `Off` | `off` |

- `HintBanner { variant, text }`：`new(variant, text)` 构造，文本按 `MAX_TEXT_CHARS` 截断，含控制字符返回
  `ControlChar`。`variant()`、`text()`、`is_blank()`。
- `StatusPill { status, label }`：`new(status, label)` 构造，标签去空白后必须非空；空白返回 `BlankText`，
  控制字符返回 `ControlChar`，标签截到 `MAX_TEXT_CHARS`。`status()`、`label()`。
- `TagChip { label, selected, removable }`：`new(label, selected, removable)` 构造，标签规则同上；
  `label()`、`is_selected()`、`is_removable()`、`set_selected(bool)`、`toggle_selected()`。

## 空白文本规则

- `HintBanner` 的文本**可以为空**：横幅可以只显示严重度颜色或图标而不带文字；空文本合法，但控制字符仍被拒绝。
- `StatusPill` 与 `TagChip` 的标签**必须非空**（去首尾空白后）；空白或纯空白返回 `BlankText`。
- 校验顺序：先查控制字符（`ControlChar`），再判空白（`BlankText`），因此含制表符的空白标签判为 `ControlChar`。

## 共享规则

- `padding_for(density)`：按 `Density`（`Compact` / `Normal` / `Comfortable`，各带 `code()`）给出卡片间距，
  分别为 4、8、16 点，均落在 `PADDING_MIN..=PADDING_MAX`。
- `radius_for(width_px)`：`width_px / 8` 后夹在 `RADIUS_MIN..=RADIUS_MAX`；宽度 0 给 `RADIUS_MIN`，确定性。
- `text_lines(text, width_chars)`：按**字符**（Unicode 标量值，中文每字计 1）估算行数，结果夹到 `MAX_TEXT_LINES`：
  - 空文本返回 0；
  - 宽度 0 无法换行，非空文本确定性返回 1（与文本长度无关）；
  - 否则返回 `ceil(字符数 / width_chars)`，非空至少为 1。

## 接口

| 项 | 说明 |
|---|---|
| `MAX_TEXT_CHARS` | 标签与文本字符上限，`256`，超出按字符边界截断 |
| `MAX_TEXT_LINES` | `text_lines` 行数估算上限，`512` |
| `MAX_REMEMBERED_SECTIONS` | `CollapseMemory` 同时记忆的区块上限，`64` |
| `PADDING_MIN` / `PADDING_MAX` | `0` / `48` |
| `RADIUS_MIN` / `RADIUS_MAX` | `0` / `32` |
| `BORDER_MIN` / `BORDER_MAX` | `0` / `8` |
| `SectionCardSpec` | `padding`、`radius`、`border`、`title_bar`；`is_valid()`、`validate()`、`Default` |
| `CollapsibleSection` | 折叠状态；`new`、`is_collapsed`、`is_expanded`、`set_collapsed`、`toggle`、`Default` |
| `CollapseMemory` | 会话级有界折叠记忆；`new`、`remember`、`is_collapsed`、`toggle`、`forget`、`clear`、`len`、`is_empty`、`capacity`、`Default` |
| `Density` | `Compact`、`Normal`、`Comfortable`；`code()` |
| `padding_for(Density)` | 按密度返回间距 |
| `radius_for(u16)` | 按宽度返回夹紧的圆角 |
| `text_lines(&str, usize)` | 行数估算 |
| `BannerVariant` / `HintBanner` | 提示横幅 |
| `PillStatus` / `StatusPill` | 状态药丸 |
| `TagChip` | 标签切片 |
| `ComponentError` | 组件错误；`code()`、英文 `Display`、`std::error::Error` |

## 错误码

`ComponentError` 的稳定短码与固定英文说明（不回显任何输入）：

| 变体 | `code()` | `Display` |
|---|---|---|
| `PaddingOutOfRange` | `padding_out_of_range` | `the padding is outside the allowed range` |
| `RadiusOutOfRange` | `radius_out_of_range` | `the radius is outside the allowed range` |
| `BorderOutOfRange` | `border_out_of_range` | `the border is outside the allowed range` |
| `BlankText` | `blank_text` | `the text is blank` |
| `ControlChar` | `control_char` | `the text contains a control character` |

## 测试

`panel_components::tests` 共 19 项，全部纯逻辑，不联网、不读时钟、不访问文件：

| 测试 | 覆盖点 |
|---|---|
| `section_spec_default_is_valid` | 默认规格各项在界内，`validate()` 通过 |
| `section_spec_validate_boundaries` | 上下界均接受；超上限分别返回 padding / radius / border 错误 |
| `density_and_radius_rules_are_bounded` | 三种密度 `code()` 与间距；`radius_for` 确定性、夹紧 |
| `collapsible_section_toggle` | 新建展开；toggle 双向；set_collapsed |
| `collapse_memory_remembers_and_toggles` | 记忆、查询、toggle、forget、clear |
| `collapse_memory_is_bounded` | 达到上限后新键拒绝，旧键仍可更新；释放后新键可入 |
| `collapse_memory_rejects_control_and_blank_keys` | 控制字符与空白键拒绝；长键有界 |
| `banner_variants_and_codes` | 四种变体 `code()`；空文本合法 |
| `banner_control_refused_and_text_bounded` | 控制字符拒绝；超长文本截断 |
| `pill_statuses_and_codes` | 五种状态 `code()`；标签去空白；空白/控制字符拒绝；超长截断 |
| `chip_selected_and_removable` | selected / removable 组合；toggle；空白/控制字符拒绝 |
| `text_lines_ascii` | ASCII 各宽度行数 |
| `text_lines_chinese` | 中文按字符计数，不按字节 |
| `text_lines_width_zero_is_deterministic` | 宽度 0 非空返回 1、空返回 0 |
| `text_lines_is_bounded` | 超长文本夹到 `MAX_TEXT_LINES`；`usize::MAX` 不溢出 |
| `blank_rules_are_documented` | 横幅允许空；药丸/切片空白拒绝 |
| `error_codes_are_unique_and_non_empty` | 五个错误短码唯一且非空 |
| `error_display_and_error_trait` | 各 `Display` 文本；可装箱为 `std::error::Error` |
| `extreme_input_never_panics` | `u16::MAX` 规格、超长文本、宽度 0 与 `usize::MAX` 均不 panic |

## 界面接入计划

本模块为 Draft，仅提供纯逻辑，不接入任何面板。后续接入分两步：

1. 用 `SectionCardSpec`、`CollapsibleSection`、`HintBanner`、`StatusPill`、`TagChip` 替换各面板里重复的卡片
   绘制代码，把散落的间距、圆角、边框数字统一为本模块的常量与 `padding_for` / `radius_for`。折叠状态迁到
   `CollapseMemory`（会话内），保持展开/收起偏好跨重绘不丢失。
2. 用户可见字符串仍走 i18n 表。每个面板约需 24 个语言键（标题、折叠/展开、空状态、各横幅与药丸标签等），
   待各面板接入时在语言包中补齐；本模块不内置任何文案，`code()` 只作为稳定键，不作为显示文本。

集成时保持只读：本模块不持有任何 `Document` 引用，也不改动文档；面板按规则读取并绘制。

## CI 说明

- 三文件改动纳入现有工作流；本次不运行 `cargo`，由 CI 执行。合并前应在 pin 的 1.97.0 工具链上确认
  `cargo build -p tracedraw` 与 `cargo clippy --workspace`（库 crate 的 `-D warnings`）无告警，`cargo test` 全绿。
- 文档 `merged-work` 检查照常运行，本 Draft 未删除任何既有测试。

## 回退

撤销本 PR 的合并提交，删除 `apps/tracedraw/src/panel_components.rs`、`lib.rs` 中的 `mod panel_components;`
以及本说明文档即可。无配置、数据或服务需要迁移或清理。
