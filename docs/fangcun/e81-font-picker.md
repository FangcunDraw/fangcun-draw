# E81 文字面板字体选择器（Issue #298）

- 日期：2026-12-27
- 基线：`origin/main` `0c1bd0f`
- 分支：`feat/e81-font-picker`
- 模型在 `apps/tracedraw/src/font_picker.rs`，界面在 `apps/tracedraw/src/ui/font_list.rs` 和 `ui/font_list/picker.rs`。
- 规格来源：Issue #298 与任务书

## 范围与边界

为文字面板的字体选择器提供纯规则：字体目录行、最近与收藏集合、按名称搜索、
预览文本、可用标志、结果上限与输入校验。宿主先用自己已有的受限字体清单构建
`FontPicker`，再由它给出应当显示的列表；选中某个键后，由宿主自己把字体应用到
文字上。

纯规则模块不读取系统字体，也不修改文档。字体清单以 `FontFace` 的形式
由宿主提供。纯逻辑约束：不使用 `std::fs`、`std::env`、`std::process`、
`SystemTime::now`、`Instant`、网络和线程，浏览器（wasm32）构建可直接编译；
非测试代码没有 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`，也没有
对外部数据的裸索引；所有结构体字面量都写全字段；只用固定工具链 1.97.0 上已有
的标准库接口。

选中某个字体是宿主行为：由宿主在用户确认后自己把字体应用到文字上，作为一次
编辑、一步撤销。本模块从不修改文档。

## 数据模型与上限

一个字体是「家族名 + 字形样式」，这一对就是它的唯一键。家族名有界，样式是四选
一的枚举，另有可用标志。

| 类型 / 常量 | 说明 |
|---|---|
| `FontFace` | `family: String`（有界）、`style: FontStyle`、`available: bool` |
| `FontStyle` | 字形样式：`Regular`、`Bold`、`Italic`、`BoldItalic` |
| `FontPicker` | 字体目录及其最近、收藏、选中与预览状态 |
| `FontFilter` | 显示过滤：`All`、`Recent`、`Favourites`、`Available` |
| `MAX_FONTS` | 目录最多容纳的字体数，`256` |
| `MAX_RECENT` | 最近集合保留的键数，`8` |
| `MAX_RESULTS` | 一次搜索返回的结果数，`32` |
| `MAX_QUERY_CHARS` | 参与匹配的搜索文本字符数，`40` |
| `MAX_PREVIEW_CHARS` | 预览文本的字符上限，`40` |
| `MAX_FAMILY_CHARS` | 家族名的字符上限，`80` |
| `DEFAULT_PREVIEW` | 默认预览样例 `"AaBbCc 0123 字体预览"` |

字形样式的稳定短码：

| 样式 | 短码 |
|---|---|
| `FontStyle::Regular` | `regular` |
| `FontStyle::Bold` | `bold` |
| `FontStyle::Italic` | `italic` |
| `FontStyle::BoldItalic` | `bold_italic` |

唯一键的构造：家族名 + 分隔字符 `U+001F`（单元分隔符）+ 样式短码。家族名不允许
控制字符，因此 `U+001F` 不会出现在家族名里，键无歧义。键由 `FontFace::key()`
给出，之后以 `&str` 形式在 `record_use`、`available`、`toggle_favourite`、
`selected` 之间传递。

构建规则（`FontPicker::new`）：目录超过 `MAX_FONTS` 个字体时以
`TooManyFonts` 拒绝；任一字体家族名为空、超过 `MAX_FAMILY_CHARS` 或含控制字符，
分别以对应错误拒绝；两个字体家族名与样式相同（键重复）时以 `DuplicateFont`
拒绝。清单顺序即目录顺序，搜索与列表都遵循这一顺序。

## 搜索与排序规则

`search(query)` 只在家族名上匹配，不回看样式。匹配为 ASCII 大小写不敏感加中文
子串：`ari` 命中 `Arial`，`ARIAL` 同样命中，`体` 命中 `宋体` 与 `黑体`。搜索文本
先截取到 `MAX_QUERY_CHARS` 个字符再比较；空查询命中全部字体。结果按目录顺序
收集，最多 `MAX_RESULTS` 个。样式词不参与匹配，例如 `bold` 不会命中一个样式为
粗体而家族名不含 `bold` 的字体。

排序规则：

- 最近集合：`record_use(key)` 把该键移到最前；已在集合中的键移动而非重复；集合
  超过 `MAX_RECENT` 时丢弃最旧的键，因此保持「最近的在前、无重复、有界」。
- 收藏集合：`toggle_favourite(key)` 在加入与移除之间切换，加入时追加到末尾，
  `favourites()` 按加入顺序返回。
- 可见行：`visible_rows(filter)` 中，`All` 先放收藏（按加入顺序），再放最近
  （最近的在前），最后放目录其余字体，每个键只出现一次；`Recent`、`Favourites`
  各自返回本集合；`Available` 按目录顺序返回可用标志为真的字体。

示例：目录为 `A,B,C,D`，收藏 `C`，最近依次记录 `B`、`D`（最近在前为 `D,B`），
则 `All` 的行为 `C,D,B,A`。

## 预览规则

预览文本是由宿主设定、供选择器展示的样例。`preview_text()` 返回当前样例，
`set_preview(sample)` 校验后替换。校验规则：非空；字符数不超过 `MAX_PREVIEW_CHARS`；
只允许可打印 ASCII、空格与中文汉字（CJK 统一表意文字 `U+4E00` 到 `U+9FFF`）。
空文本以 `EmptyPreview` 拒绝，超长以 `PreviewTooLong` 拒绝，出现其他字符（例如
控制字符或表情符号）以 `ForbiddenPreviewCharacter` 拒绝；校验失败时样例不变。
默认样例 `DEFAULT_PREVIEW` 本身满足这些规则。

## 接口

| 项 | 说明 |
|---|---|
| `FontFace::new(family, style, available) -> Result<FontFace, FontError>` | 构造并校验家族名 |
| `FontFace::family() / style() / available()` | 只读访问器 |
| `FontFace::key() -> String` | 唯一键（家族名 + `U+001F` + 样式短码） |
| `FontStyle::ALL / code()` | 全部样式与稳定短码 |
| `FontFilter::ALL / code()` | 全部过滤与稳定短码 |
| `FontPicker::new(faces: Vec<FontFace>) -> Result<FontPicker, FontError>` | 构建目录并校验数量、合法性与键唯一 |
| `face_count() / faces()` | 目录规模与整段目录 |
| `search(query) -> Vec<&FontFace>` | 名称搜索，有界结果 |
| `recent() -> Vec<&FontFace>` | 最近集合，最近的在前 |
| `record_use(key) -> Result<(), FontError>` | 记录一次使用，移动并限界 |
| `favourites() -> Vec<&FontFace>` | 收藏集合，按加入顺序 |
| `is_favourite(key) -> bool` | 是否收藏 |
| `toggle_favourite(key) -> Result<bool, FontError>` | 切换收藏，返回新状态 |
| `available(key) -> Result<bool, FontError>` | 查询可用标志 |
| `selected(key) -> Result<(), FontError>` | 设定选中 |
| `selected_key() / selected_face()` | 当前选中 |
| `preview_text() -> &str` | 当前预览样例 |
| `set_preview(sample) -> Result<(), FontError>` | 校验并替换预览样例 |
| `visible_rows(filter: FontFilter) -> Vec<&FontFace>` | 按过滤给出可见行 |

```rust
use crate::font_picker::{FontFace, FontFilter, FontPicker, FontStyle};

let faces = vec![
    FontFace::new("Arial", FontStyle::Regular, true)?,
    FontFace::new("宋体", FontStyle::Bold, true)?,
];
let mut picker = FontPicker::new(faces)?;

let hits = picker.search("ari");       // Arial
let rows = picker.visible_rows(FontFilter::All);
if let Some(first) = picker.faces().first() {
    let _ = first.key();
}
```

`search` 与各集合返回对目录内字体的借用，调用方先持有 `FontPicker`，不要对临时
值取借用。

## 错误码

`FontError` 的稳定 snake_case 短码（`code()`）与英文 `Display`：

| 变体 | 短码 | 含义 |
|---|---|---|
| `EmptyFamily` | `empty_family` | 家族名为空 |
| `FamilyTooLong` | `family_too_long` | 家族名超过 `MAX_FAMILY_CHARS` 字符 |
| `ForbiddenFamilyCharacter` | `forbidden_family_character` | 家族名含控制字符 |
| `TooManyFonts` | `too_many_fonts` | 目录超过 `MAX_FONTS` 个字体 |
| `DuplicateFont` | `duplicate_font` | 家族名与样式重复 |
| `UnknownFont` | `unknown_font` | 键不在目录中 |
| `EmptyPreview` | `empty_preview` | 预览样例为空 |
| `PreviewTooLong` | `preview_too_long` | 预览样例超过 `MAX_PREVIEW_CHARS` 字符 |
| `ForbiddenPreviewCharacter` | `forbidden_preview_character` | 预览样例含非可打印 ASCII、空格或汉字的字符 |

错误信息为固定英文句子，纯 ASCII，不携带被拒绝的原字符串。`FontError` 实现
`Display` 与 `std::error::Error`。

## 测试

`font_picker::tests` 共 14 项，全部在模块内完成，不联网、不读时钟、不访问文件。

| 测试 | 覆盖点 |
|---|---|
| `build_refuses_an_invalid_family` | 空、超长、含控制字符的家族名被构建拒绝，构造函数同样拒绝，中文家族名可通过 |
| `build_refuses_a_duplicate_key` | 家族名与样式相同判重复；同家族不同样式为不同键 |
| `build_refuses_too_many_faces` | 超过 `MAX_FONTS` 判 `TooManyFonts` |
| `search_matches_ascii_case_insensitively_and_chinese` | 大小写不敏感、中文子串、样式词不参与、空查询命中全部 |
| `search_results_are_bounded` | 命中多于上限时结果截断到 `MAX_RESULTS` |
| `recent_is_most_recent_first_without_duplicates` | 最近的在前，重复使用移动而非重复 |
| `recent_is_bounded` | 超过 `MAX_RECENT` 丢弃最旧，保留最新且无重复 |
| `favourites_toggle_on_and_off` | 收藏加入与移除切换，返回新状态 |
| `availability_flag_and_filter` | `available()` 标志与 `Available` 过滤一致 |
| `preview_bounds_and_character_rules` | 空、超长、控制字符、表情被拒，默认样例有效，失败不改样例 |
| `visible_rows_put_favourites_then_recent_then_the_rest` | `All` 顺序为收藏、最近、其余；`Recent`、`Favourites` 各自正确 |
| `unknown_key_is_refused_and_selection_round_trips` | 未知键在记录、可用、收藏、选中处均被拒；选中往返正确 |
| `error_codes_are_unique_and_messages_are_english` | 9 个短码唯一且只含小写字母与下划线，`Display` 纯 ASCII，`std::error::Error` 可用 |
| `extreme_input_never_panics` | 4096 字符查询与各类畸形键不 panic；极端预览被拒；四种过滤都安全返回 |

## 接入与验收

文字面板和属性面板的「字符」分区沿用同一个下拉框。点击字体框或箭头后输入中文或英文，按名称和字体元数据中的英文别名查找。完全匹配排在前缀和子串之前。关闭 EN 只隐藏英文副名，仍可搜索。展开已有筛选器可按字形、字重、文字系统等分类。在窄屏下，筛选器和列表在同一弹层中切换。

「全部」按收藏、最近、其余字体去重排列。点星标会切换整个字体家族的收藏，复用字体管理器已有的 `favorites` 字形键。一个家族内已有部分收藏时，取消星标会移除这个家族已收藏的字形。最近使用的显示开关和条数沿用选项设置。没有新增持久化字段、接口或语言键。

界面与纯模型共用名称匹配和 `FontPicker::grouped` 排序。界面直接使用宿主的完整目录引用，避免因模型单次目录和搜索上限而漏掉后面的字体。字体信息沿用现有缓存，按每批 24 个、每帧约 8 毫秒预算分批读取。列表使用 `show_rows` 虚拟滚动，只有可见行绘制字体预览。当前字体高亮，符号或无法预览的字体保留界面字体回退。

上下键切换预览，Esc 取消，Enter 或点击确认。原有 `text_font_list` 结束临时预览后由字符面板调用 `apply_text_style` 更新选区，可一步撤销。无文字选区时仍询问是否修改新文字默认值。文档格式、缺字替代和嵌入字体策略不变。

```sh
cargo test -p tracedraw --lib -- font_picker:: font_list:: --test-threads=1
```

`picker_matches_both_names_and_keeps_the_full_catalogue` 检查中英文检索、收藏和最近去重以及 1,500 项离线目录的查找。`ui_pr396_shots` 在 180 与 320 点宽度下模拟点击星标和分组、键盘选择、查询替代字体与单步撤销。设置 `FANGCUN_SHOTS` 为输出目录可额外导出 100% 和 150% 软件渲染截图。实际结果记录在 PR 中。实机复核应覆盖输入法、长名称、缺字回退和高分屏。

## 回退

回退本项合并提交即可。字体管理器收藏和最近使用保持已有设置格式，回退无需迁移文档。
