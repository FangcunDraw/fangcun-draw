# E168 Shared Save Drawing dialog (#484)

This integrates the template from #593 with the editor. Save without a
destination and Save As use the same picker, format fields, collapsible
properties, path preview and action row. The first save keeps the existing
Save Drawing title. Saving back to an existing file still writes directly.
The system file picker, overwrite check, downloads, Android picker, packaging
and selection copies continue to use the existing paths.

## Implementation

- The entry points select SaveKind in app.rs and ui/save_as.rs.
- SaveDialogTemplate owns the preview, options state and action order.
  The path displayed can be shortened. It is never passed to a writer.
- DrawingVersion checks the active format before a file is written.
  Native drawings and CDR remain the only two drawing formats. Export
  presets in the original model do not enable additional file writers.
  Old native preferences still use the packed writer's version floor.
- The picker and fields can scroll in both directions on small screens.
  The primary action stays outside that region. The properties start
  expanded to preserve the previous controls.

## Verification and rollback

The original template tests remain. New tests cover both entry points,
bounded screens, folding, version refusal, package and path display.
Check the cloud build and real dialogs separately, including replacing
a file and cancelling the native picker. Revert the integration commit
to restore the previous layout. No document format changes are required.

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
