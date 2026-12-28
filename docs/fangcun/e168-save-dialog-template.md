# E168 保存对话框统一模板（Issue #484）

分支：`feat/e168-save-dialog-template`（基于最新 `origin/main` 的 git worktree）

范围（只改三处，不碰其他文件）：

- 新增 `apps/tracedraw/src/save_dialog_template.rs`（纯逻辑模块，含单元测试）。
- `apps/tracedraw/src/lib.rs` 增加一行 `mod save_dialog_template;`（位于松散的字母顺序 `s` 分组内，`mod resample;` 与 `mod script_debug;` 之间，未重排、未改动其他行）。
- 新增本文件 `docs/fangcun/e168-save-dialog-template.md`。

语言包与截图由后续 PR 负责，本分支不做。

## 目标与范围

Issue #484 要求把「保存 / 另存为」对话框统一为一份公共模板：路径展示、格式选择、选项折叠区、主按钮固定位置。验收条件为：两个对话框行为与外观统一；格式选项校验；渲染测试覆盖。

本模块只交付「模板的纯逻辑层」：

- 用同一个 `SaveDialogTemplate` 同时派生 Save 与 Save As 两个对话框的行为规则，使二者不会各自漂移。
- 提供路径展示字符串的生成规则（有界、确定、不切断字符、拒绝控制字符与超长输入）。
- 提供格式选择与校验（有序、有界，拒绝该类型不提供的格式；复用既有的导出格式目录）。
- 提供选项区（折叠 / 展开状态跨格式切换保留；选项内容随格式变化；切换格式丢弃不再适用的选项）。
- 提供按钮规则（固定顺序、主按钮恒在最后、主按钮永远不是破坏性动作）。
- 提供一个「报告第一个问题」的校验步骤，返回类型化错误，错误信息固定为英文且从不回显调用方传入的文本。

明确不在本次范围：任何界面绘制、事件处理、真实文件读写、i18n 文案内容、截图与语言包。界面由维护者在后续 PR 接线。

## 模块边界与分工

本模块不重复既有的两件事：

1. `apps/tracedraw/src/dialog_model.rs` 是通用模态对话框骨架（种类、焦点规则、Esc / Enter、可滚动的正文窗口）。本模块不重建对话框骨架，只在文档注释中引用它作为上层分工说明。
2. `apps/tracedraw/src/export_options.rs` 是导出格式目录及其校验。本模块**直接复用**其中的 `ExportFormat` 枚举，不另起一套格式清单。

具体复用方式：

- 格式类型直接使用 `crate::export_options::ExportFormat`（其定义为 `pub enum ExportFormat { Pdf, Svg, Png, Tiff, Cdr }`，并提供 `pub const ALL`、`id()`、`label()`、`capabilities()`）。本模块只在 `ExportFormat::ALL` 上取子集与排序，不新增并行目录。
- 选项是否适用直接读取 `ExportFormat::capabilities()` 返回的 `FormatCapabilities`（公开字段 `vector / raster / bleed / dpi`），不另开一张「选项支持表」。

与 `apps/tracedraw/src/ui/save_as.rs`（现有另存为界面）的关系：该文件是界面层，本模块是它的纯逻辑底座；本次不改 `ui/save_as.rs`。

## 公开接口

常量（`MAX_*` 上界，全部为 `pub const`）：

- `MAX_NAME_CHARS: usize = 120`：文件名最大字符数，超过即 `NameTooLong`。
- `MAX_PATH_CHARS: usize = 512`：整条路径最大字符数，也是路径展示的最大长度，超过即 `PathTooLong`。
- `MAX_FORMATS: usize = 8`：单类型可提供格式数量的上界。
- `MAX_OPTIONS: usize = 4`：单次可提供选项数量的上界。

类型与主要方法：

- `enum SaveKind { Save, SaveAs }`
  - `const ALL: [SaveKind; 2]`，`id() -> &'static str`（`"save"` / `"save_as"`），`from_id(&str) -> Option<SaveKind>`，`label_key() -> &'static str`（`"dialog.save"` / `"dialog.save_as"`）。
  - `formats() -> &'static [ExportFormat]`：该类型提供的有序格式。Save 为 `[Pdf, Cdr]`（紧凑子集），Save As 为 `ExportFormat::ALL` 全量目录。
  - `default_format() -> ExportFormat`：取 `formats()` 的第一个。
- `enum SaveOption { Resolution, Bleed, Flatten }`
  - `const ALL`，`id()`（`"resolution"` / `"bleed"` / `"flatten"`），`label_key()`。
  - `applies_to(ExportFormat) -> bool`：读该格式的 `capabilities()`（Resolution 对应 `dpi`，Bleed 对应 `bleed`，Flatten 对应 `raster`）。
- `enum SaveButton { Options, Discard, Cancel, Save }`
  - `const ALL`，`id()`（`"options"` / `"discard"` / `"cancel"` / `"save"`），`label_key()`。
  - `is_primary()`：仅 `Save` 为真。`is_destructive()`：仅 `Discard` 为真。
- `struct SaveDialogTemplate`
  - `new(kind: SaveKind, dir: &str, name: &str) -> Self`
  - `with_discard(bool) -> Self`：是否附带破坏性的 Discard 按钮。
  - 读取：`kind()`、`dir()`、`name()`、`format()`、`formats()`、`allow_discard()`。
  - 编辑：`set_dir(&str)`、`set_name(&str)`。
  - 路径展示：`display_path() -> Result<String, SaveError>`。
  - 格式：`select_format(ExportFormat) -> Result<(), SaveError>`。
  - 选项：`available_options() -> Vec<SaveOption>`、`enabled_options() -> &[SaveOption]`、`options_open() -> bool`、`set_options_open(bool)`、`toggle_options() -> bool`、`set_option(SaveOption, bool) -> bool`。
  - 按钮：`buttons() -> &[SaveButton]`、`primary_button() -> SaveButton`、`primary_is_last() -> bool`、`primary_is_destructive() -> bool`。
  - 校验：`validate() -> Result<(), SaveError>`。
- 自由函数 `display_path(dir: &str, file: &str) -> Result<String, SaveError>`（模板方法的实现底座，可单独复用与测试）。
- `enum SaveError`：实现 `std::error::Error` 与 `Display`，含 `const ALL`，`code() -> &'static str` 返回唯一稳定 snake_case 码。

错误码（`code()`）与固定英文信息（`Display`）：

| 变体 | `code()` | `Display` |
| --- | --- | --- |
| `EmptyName` | `empty_name` | the file name is empty |
| `ControlCharacter` | `control_character` | the text contains a control character |
| `InvalidCharacter` | `invalid_character` | the file name contains an invalid character |
| `NameTooLong` | `name_too_long` | the file name exceeds the maximum length |
| `UnsupportedFormat` | `unsupported_format` | the format is not offered by this dialog |
| `PathTooLong` | `path_too_long` | the path exceeds the maximum length |

## 架构说明

- 单一模板派生两个对话框：`SaveDialogTemplate::new(kind, ...)` 依据 `SaveKind` 提供格式、标题键与默认格式，两条对话框共用同一套规则（按钮顺序、选项适用性、校验顺序），因此行为不会漂移。
- 按钮固定顺序：无 Discard 时 `[Options, Cancel, Save]`；有 Discard 时 `[Options, Discard, Cancel, Save]`。两种情况主按钮 `Save` 恒在最后；破坏性动作 `Discard` 永不为主按钮，也永不位于最后。
- 路径展示：`display_path` 先拒绝控制字符，再对「文件名单个组件超过 `MAX_PATH_CHARS`」报 `PathTooLong`；目录较短时原样拼接，目录较长时只保留末尾 `DIR_TAIL_CHARS`（48）个字符并以 `...` 前缀缩短，最后整体裁剪到 `MAX_PATH_CHARS`。全程按字符（`chars()`）处理，绝不切断多字节字符，也绝不触碰文件系统。展示分隔符固定为 `/`（仅用于显示，与宿主无关）。
- 格式校验：`select_format` 若目标格式不在 `kind.formats()` 中则返回 `UnsupportedFormat` 且选择保持不变；成功时先更新选择，再按新格式重算可用选项，仅保留仍然适用的已启用选项（按 `SaveOption::ALL` 的规范顺序重建），折叠状态 `options_open` 不受影响。
- 选项适用性：由 `format.capabilities()` 推导。例如 PDF 提供 Resolution / Bleed / Flatten；PNG 无 bleed，故切换 PDF 到 PNG 会丢弃 Bleed、保留 Resolution；SVG 三者皆无，切换后选项清空。
- 校验顺序（`validate` 报告第一个问题）：空名 → 名字含控制字符 → 名字含非法字符（路径分隔符 `/` 或 `\`）→ 名字超长 → 格式不被该类型提供 → 路径超长。函数只返回类型化错误，错误信息为固定英文，从不拼接调用方文本。

## 数据说明

- `SaveDialogTemplate` 的字段全部私有，经由构造器与设置器写入，保证上界、按钮顺序与选项不变量始终成立。
- `dir` 与 `name` 保留调用方输入的编辑缓冲原文（用于界面继续编辑）；所有对外展示与校验都按上界处理：路径展示裁剪到 `MAX_PATH_CHARS`，错误信息不回显原文。
- `enabled_options` 始终是当前格式可用选项的子集，且按 `SaveOption::ALL` 的规范顺序存储，长度不超过 `MAX_OPTIONS`。
- `buttons` 为构造时解析出的固定按钮行，长度与内容只取决于 `allow_discard`，与格式无关。
- 所有算术用 `saturating_add`，切片访问一律用 `first()` / `last()` / `iter()` 等安全接口，不使用外部数据上的裸下标。
- 本模块只依赖 `std` 与 `crate::export_options::ExportFormat`，不使用 `std::fs` / `std::env` / `std::process` / 时钟 / 线程 / 网络，可在 `wasm32` 编译。

## 测试

测试位于同文件 `#[cfg(test)] mod tests`，共 **17** 个确定性离线单元测试，覆盖验收要点：

1. `kind_ids_labels_and_all`：两种类型 id / label 键 / `ALL` / `from_id` 往返与未知 id。
2. `both_kinds_share_default_format_and_bounds`：两种类型均由同一规则派生，默认格式为所提供格式的第一个，主按钮恒为 `Save` 且居末。
3. `path_display_short_is_deterministic`：短路径展示包含文件名、确定可复现、空目录仅显示文件名。
4. `path_display_long_dir_is_shortened`：超长目录被缩短为 `.../尾部/文件名` 且有界。
5. `path_display_rejects_bad_input`：控制字符与超长文件名被拒绝。
6. `validate_name_problems`：空名、纯空白、控制字符、非法字符（两种分隔符）、名字超长、合法名字通过。
7. `format_list_order_and_bound`：Save 顺序为 `[pdf, cdr]`；Save As 等于 `ExportFormat::ALL` 的顺序；均不超过 `MAX_FORMATS`。
8. `selecting_format_validates_offer`：选择被提供的格式成功；选择不被提供的格式报错且选择不变。
9. `options_default_closed_and_empty`：选项区默认关闭且为空；可折叠；PDF 提供 Resolution / Bleed / Flatten，数量不超过 `MAX_OPTIONS`。
10. `options_state_remembered_across_format_change`：展开后跨格式切换仍展开。
11. `options_dropped_when_they_no_longer_apply`：PDF 启用 Bleed + Resolution，切 PNG 丢弃 Bleed 保留 Resolution，切 SVG 全部清空。
12. `set_option_ignores_unavailable_option`：格式不提供的选项被忽略；同格式重选保留已启用项；重复设置返回无变化。
13. `button_order_primary_last_and_not_destructive`：按钮顺序 `[options, cancel, save]`，主按钮居末且非破坏性，按钮均有 label 键。
14. `primary_never_destructive_with_discard`：带 Discard 时顺序 `[options, discard, cancel, save]`，主按钮仍为 `Save` 且居末，Discard 非主按钮。
15. `first_problem_validation_order`：控制字符先于超长路径；非法字符先于名字超长；名字超长先于路径超长；合法名字 + 长目录报路径超长；空名最先。
16. `every_error_code_and_display`：全部错误码唯一非空；`Display` 文案固定；可作为 `Box<dyn std::error::Error>`。
17. `extreme_inputs_never_panic`：空输入、多字节目录与文件名有界不 panic、超大文件名被拒、超大名字校验为 `NameTooLong`、选项全开全关不 panic。

## 未接入界面的说明

本模块为「未接线」的纯逻辑层，文件首行以 `#![allow(dead_code)]` 允许尚未被调用的公开接口存在。当前没有任何界面调用它，`ui/save_as.rs` 等界面文件均未改动。

维护者后续接线时需要做的事（不在本次范围）：

- 在 `ui/save_as.rs` 中用一个 `SaveDialogTemplate`（Save As 用 `SaveKind::SaveAs`，快捷保存用 `SaveKind::Save`）驱动路径行、格式下拉、选项折叠区与按钮行。
- 路径行用 `template.display_path()` 的返回字符串展示；格式下拉遍历 `template.formats()`；选格式时调用 `select_format`；选项区用 `available_options()` 与 `enabled_options()`；按钮行用 `buttons()`，并把主按钮固定放在最后。
- 保存前调用 `validate()`，把返回的 `SaveError` 用 `code()` 或 `Display()` 映射到界面提示（文案与翻译由后续 PR 补）。
- 语言包键（`SaveKind::label_key`、`SaveOption::label_key`、`SaveButton::label_key` 返回的键）需在正式接线时补入语言表。

## 回退步骤

本分支只新增一个模块文件、在 `lib.rs` 追加一行 `mod`、新增本文件，未改动任何既有逻辑，回退安全：

1. 撤销提交：`git revert <commit>`（推荐，保留历史）。
2. 或丢弃分支：`git branch -D feat/e168-save-dialog-template`（远端未推送，删除无副作用）。
3. 若已合并并需彻底移除：删除 `apps/tracedraw/src/save_dialog_template.rs` 与 `docs/fangcun/e168-save-dialog-template.md`，并从 `apps/tracedraw/src/lib.rs` 删除 `mod save_dialog_template;` 一行。既有功能（保存 / 另存为界面、导出格式、通用对话框骨架）不受影响。

## 验证情况

本机没有 Rust 工具链（无 `cargo` / `rustc`），因此未本地编译、未本地运行测试；编译与测试由 GitHub Actions 云端验证。所有代码为纯逻辑、无 I/O，理论上可在 `wasm32` 编译。

已执行的本地静态检查：

- 全文件扫描：无 em dash（U+2014）、无 en dash（U+2013）。
- 非测试代码（`#[cfg(test)]` 之前）扫描：无 `unwrap`（仅有允许的 `unwrap_or`）、无 `expect`、无 `panic!` / `todo!` / `unimplemented!` / `unreachable!`；无 `std::fs` / `std::env` / `std::process` / `Instant` / `SystemTime` / 线程 / 网络。
- 无对外部数据使用裸下标；算术使用 `saturating_add`；字符处理使用 `chars()`，不切断多字节字符。
- `lib.rs` 的改动经 `git diff` 确认为单行新增，未重排、未触碰其他行。
